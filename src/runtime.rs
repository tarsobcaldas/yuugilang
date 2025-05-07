use crate::channel::{ChannelInternal, SessionAction};
use crate::error::{LinearError::*, SessionError::*, SyntaxError::*, ArenaError::*};
use crate::game_semantics::{eval_game, Arena};
use crate::syntax::{insert_var, Env, LinearEnv, Memory, Term, Type, TypeEnv, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::error::Error;
use std::rc::Rc;

#[derive(Debug, Clone)]
pub struct Process {
    pub term: Term,
    pub env: Env,
    pub linear_env: LinearEnv,
    pub memory: Memory,
    pub current_node: Option<usize>,
    pub causal_context: Vec<usize>,
    pub continuations: Vec<Term>,
}

impl Process {
    pub fn new(term: Term) -> Self {
        Process {
            term,
            env: Env::new(),
            linear_env: LinearEnv::new(),
            current_node: None,
            causal_context: Vec::new(),
            memory: Memory::new(),
            continuations: Vec::new(),
        }
    }

    pub fn with_causal_node(&self, node_id: usize) -> Self {
        let mut new_process = self.clone();
        new_process.causal_context = vec![node_id];
        new_process
    }

    pub fn with_term(&self, term: Term) -> Self {
        let mut new_process = self.clone();
        new_process.term = term;
        new_process
    }

    pub fn split_parallel(self) -> Result<(Process, Process), Box<dyn Error>> {
        if let Term::Parallel(left, right) = self.term {
            let (left_env, right_env) = self.linear_env.split()?;

            let left_process = Process {
                term: *left,
                env: self.env.clone(),
                linear_env: left_env,
                memory: self.memory.clone(),
                current_node: self.current_node,
                continuations: self.continuations.clone(),
                causal_context: self.causal_context.clone(),
            };

            let right_process = Process {
                term: *right,
                env: self.env.clone(),
                linear_env: right_env,
                memory: self.memory.clone(),
                current_node: self.current_node,
                continuations: self.continuations.clone(),
                causal_context: self.causal_context.clone(),
            };

            Ok((left_process, right_process))
        } else {
            Err(Box::new(InvalidParallelTerm))
        }
    }

    pub fn current_session_action(&self) -> Option<SessionAction> {
        match &self.term {
            Term::Send(_, _) => Some(SessionAction::Send(Type::Unit)),
            Term::Receive(_, _, _) => Some(SessionAction::Receive(Type::Unit)),
            Term::Select(_, label, _) => label.get_session_type(),
            Term::Offer(_, _) => Some(SessionAction::Branch(vec![])),
            Term::Link(_,_) => Some(SessionAction::End),
            _ => None,
        }
    }

    pub fn get_arena_nodes(&self) -> Option<(usize, usize)> {
        match (self.current_node, self.causal_context.last()) {
            (Some(current), Some(parent)) => Some((current, *parent)),
            _ => None
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Runtime {
    pub processes: Vec<Process>,
    pub channels: HashMap<String, Rc<RefCell<ChannelInternal>>>,
    pub type_env: TypeEnv,
    pub linear_env: LinearEnv,
    pub arena: Arena
}

impl Runtime {
    pub fn new() -> Self {
        Runtime {
            processes: Vec::new(),
            channels: HashMap::new(),
            type_env: TypeEnv::new(),
            linear_env: LinearEnv::new(),
            arena: Arena::new(),
        }
    }

    pub fn get_type(&self, name: &str) -> Type {
        self.type_env
            .get_type(name)
            .unwrap_or_else(|| panic!("Undefined type for {}", name))
    }

    pub fn type_check(&mut self, term: &Term) -> Result<Type, Box<dyn Error>> {
        match term {
            Term::NewChannel(name, body) => {
                let body_type = self.type_check(body)?;
                let is_linear = matches!(body_type, Type::Linear(_));
                if is_linear {
                    self.linear_env.insert(name.clone(), (Value::Unit, false))
                }
                let channel_type = Type::Channel(Box::new(body_type));
                Ok(channel_type)
            }

            Term::Send(channel, value) => {
                let channel_type = self.type_check(channel)?;
                let value_type = self.type_check(value)?;

                if let Type::Channel(content_type) = channel_type {
                    if let Type::Session(action) = &*content_type {
                        if let SessionAction::Send(expected_type) = action.as_ref() {
                            if &value_type != expected_type {
                                return Err(Box::new(TypeMismatch(
                                    value_type,
                                    expected_type.clone(),
                                )));
                            }
                            return Ok(Type::Unit);
                        }
                    }
                }
                Err(Box::new(InvalidSendOperation))
            }

            Term::Select(channel, label, continuation) => {
                let channel_type = self.type_check(channel)?;
                let label_type = if let Some(label_type) = label.get_session_type() {
                    label_type
                } else {
                    return Err(Box::new(ExpectedSessionType));
                };
                let continuation_type = self.type_check(continuation)?;
                if let Type::Channel(content_type) = channel_type {
                    if let Type::Session(action) = &*content_type {
                        if let SessionAction::Select(actions) = action.as_ref() {
                            if !actions.iter().any(|a| a.dual() == label_type) {
                                return Err(Box::new(InvalidBranchSelection(
                                    SessionAction::Select(actions.clone()),
                                    label_type,
                                )));
                            }
                            return Ok(continuation_type);
                        }
                    }
                }
                Err(Box::new(ExpectedSessionChannel))
            }

            Term::Receive(channel, var, body) => {
                let channel_type = self.type_check(channel)?;
                if let Type::Channel(content_type) = channel_type {
                    self.type_env
                        .variables
                        .insert(var.clone(), *content_type.clone());
                    self.type_check(body)
                } else {
                    Err(Box::new(ExpectedChannelType))
                }
            }

            Term::Parallel(p1, p2) => {
                let type1 = self.type_check(p1)?;
                let type2 = self.type_check(p2)?;
                Ok(Type::Par(Box::new(type1), Box::new(type2)))
            }

            Term::Replicate(process) => {
                let process_type = self.type_check(process)?;
                let clone = process_type.clone();
                Ok(Type::Par(Box::new(process_type), Box::new(clone)))
            }

            Term::Offer(channel_term, branches) => {
                let channel_type = self.type_check(channel_term)?;
                let session_action;
                match channel_type {
                    Type::Channel(t) => {
                        if let Type::Session(action) = &*t {
                            session_action = action;
                            let expected_actions = match **session_action {
                                SessionAction::Branch(ref actions) => actions,
                                _ => return Err(Box::new(ExpectedBranch)),
                            };

                            if branches.len() != expected_actions.len() {
                                return Err(Box::new(BranchCountMismatch(
                                    branches.len(),
                                    expected_actions.len(),
                                )));
                            }

                            let mut return_types = Vec::new();
                            for (i, (label, body)) in branches.iter().enumerate() {
                                let label_action =
                                    label.get_session_type().ok_or(ExpectedSessionChoice)?;

                                if label_action != expected_actions[i].dual() {
                                    return Err(Box::new(InvalidBranchSelection(
                                        expected_actions[i].clone(),
                                        label_action,
                                    )));
                                }

                                let body_type = self.type_check(body)?;
                                return_types.push(body_type);
                            }

                            let first_type = return_types.first().ok_or(EmptyBranchList)?;
                            for t in &return_types {
                                if t != first_type {
                                    return Err(Box::new(BranchTypeMismatch(
                                        first_type.clone(),
                                        t.clone(),
                                    )));
                                }
                            }

                            Ok(first_type.clone())
                        } else {
                            Err(Box::new(ExpectedSessionChannel))
                        }
                    }
                    _ => Err(Box::new(ExpectedSessionChannel)),
                }
            }

            Term::Rec(var, body) => {
                let mut rec_type = Type::Rec(var.clone(), Box::new(Type::Unit));
                self.type_env
                    .variables
                    .insert(var.clone(), rec_type.clone());

                let body_type = self.type_check(body)?;

                if let Type::Rec(_, ref mut inner) = rec_type {
                    *inner = Box::new(body_type.clone());
                }

                Ok(body_type)
            }

            Term::Link(chan1, chan2) => {
                let t1 = self.type_check(chan1)?;
                let t2 = self.type_check(chan2)?;

                let (s1, s2) = match (t1.clone(), t2.clone()) {
                    (Type::Channel(t1), Type::Channel(t2)) => {
                        if let (Type::Session(s1), Type::Session(s2)) = (&*t1, &*t2) {
                            (s1.clone(), s2.clone())
                        } else {
                            return Err(Box::new(ExpectedChannelType));
                        }
                    }
                    _ => return Err(Box::new(ExpectedChannelType)),
                };

                if s1 != s2 {
                    return Err(Box::new(ChannelTypeMismatch(t1, t2)));
                }

                Ok(Type::Unit)
            }

            Term::Split(tensor, cont) => {
                let tensor_type = self.type_check(tensor)?;

                let (t1, t2) = match tensor_type {
                    Type::Tensor(left, right) => (left, right),
                    _ => return Err(Box::new(ExpectedTensorType)),
                };

                let old_env = self.type_env.clone();
                self.type_env.variables.insert("_left".into(), *t1);
                self.type_env.variables.insert("_right".into(), *t2);

                let cont_type = self.type_check(cont)?;

                self.type_env = old_env;

                Ok(cont_type)
            }

            Term::Seq(t1, t2) => {
                self.type_check(t1)?;
                let t2_type = self.type_check(t2)?;
                Ok(t2_type)
            }

            Term::Promote(term) => {
                let t = self.type_check(term)?;
                Ok(Type::OfCourse(Box::new(t)))
            }

            Term::Derelict(term) => {
                let t = self.type_check(term)?;
                match t {
                    Type::OfCourse(content) => Ok(*content),
                    _ => Err(Box::new(ExpectedExponentialType)),
                }
            }

            Term::Val(value) => {
                let value_type = match value {
                    Value::Int(_) => Type::Int,
                    Value::Bool(_) => Type::Bool,
                    Value::Unit => Type::Unit,
                    Value::Channel(_) => Type::Channel(Box::new(Type::Unit)),
                    _ => return Err(Box::new(ExpectedFunction)),
                };
                Ok(value_type)
            }

            Term::App(f, arg) => {
                let f_type = self.type_check(f)?;
                let arg_type = self.type_check(arg)?;

                if let Type::Function(param_type, return_type) = f_type {
                    if &arg_type != param_type.as_ref() {
                        return Err(Box::new(FunctionTypeMismatch(*param_type, arg_type)));
                    }
                    Ok(*return_type)
                } else {
                    Err(Box::new(ExpectedFunctionType))
                }
            }

            Term::Fix(var, body) => {
                let body_type = self.type_check(body)?;
                let lambda_type = Type::Function(Box::new(Type::Unit), Box::new(body_type.clone()));
                self.type_env
                    .variables
                    .insert(var.clone(), lambda_type.clone());
                Ok(body_type)
            }

            Term::If(cond, t, f) => {
                let cond_type = self.type_check(cond)?;
                if cond_type != Type::Bool {
                    return Err(Box::new(ExpectedBoolean));
                }
                let t_type = self.type_check(t)?;
                let f_type = self.type_check(f)?;
                if t_type != f_type {
                    return Err(Box::new(BranchTypeMismatch(t_type, f_type)));
                }
                Ok(t_type)
            }

            Term::Add(lhs, rhs) => {
                let lhs_type = self.type_check(lhs)?;
                let rhs_type = self.type_check(rhs)?;
                if lhs_type != Type::Int || rhs_type != Type::Int {
                    return Err(Box::new(ExpectedInteger));
                }
                Ok(Type::Int)
            }

            Term::Equal(lhs, rhs) => {
                let lhs_type = self.type_check(lhs)?;
                let rhs_type = self.type_check(rhs)?;
                if lhs_type != rhs_type {
                    return Err(Box::new(TypeMismatch(lhs_type, rhs_type)));
                }
                Ok(Type::Bool)
            }

            Term::Ref(t) => {
                let t_type = self.type_check(t)?;
                Ok(Type::Ref(Box::new(t_type)))
            }

            Term::Get(t) => {
                let t_type = self.type_check(t)?;
                if let Type::Ref(inner_type) = t_type {
                    Ok(*inner_type)
                } else {
                    Err(Box::new(ExpectedReferenceType))
                }
            }

            Term::Set(t1, t2) => {
                let t1_type = self.type_check(t1)?;
                let t2_type = self.type_check(t2)?;
                if let Type::Ref(inner_type) = t1_type {
                    if &t2_type != inner_type.as_ref() {
                        return Err(Box::new(TypeMismatch(*inner_type, t2_type)));
                    }
                    Ok(Type::Unit)
                } else {
                    Err(Box::new(ExpectedReferenceType))
                }
            }

            Term::TensorPair(t1, t2) => {
                let t1_type = self.type_check(t1)?;
                let t2_type = self.type_check(t2)?;
                Ok(Type::Tensor(Box::new(t1_type), Box::new(t2_type)))
            }

            Term::Merge(t1, t2) => {
                let t1_type = self.type_check(t1)?;
                let t2_type = self.type_check(t2)?;
                if let (Type::Tensor(left1, right1), Type::Tensor(left2, right2)) =
                    (t1_type, t2_type)
                {
                    if left1 != left2 || right1 != right2 {
                        return Err(Box::new(TypeMismatch(
                            Type::Tensor(left1, right1),
                            Type::Tensor(left2, right2),
                        )));
                    }
                    Ok(*left1)
                } else {
                    Err(Box::new(ExpectedTensorType))
                }
            }

            Term::Bottom => Ok(Type::Unit),
        }
    }

    pub fn eval_concurrent(&mut self, term: Term) -> Result<(), Box<dyn Error>> {
        match term {
            Term::NewChannel(name, body) => {
                let channel = Rc::new(RefCell::new(ChannelInternal::new(&name)));
                self.channels.insert(name.clone(), channel.clone());
                let mut process = Process::new(*body);
                insert_var(
                    &mut process.env,
                    name.clone(),
                    Value::Channel(channel.clone()),
                );
                self.processes.push(process);
                Ok(())
            }

            Term::Parallel(p1, p2) => {
                let (env1, env2) = self.split_linear_env()?;
                let mut runtime1 = Runtime {
                    linear_env: env1,
                    channels: self.channels.clone(),
                    ..self.clone()
                };

                let mut runtime2 = Runtime {
                    linear_env: env2,
                    channels: self.channels.clone(),
                    ..self.clone()
                };

                runtime1.eval_concurrent(*p1)?;
                runtime2.eval_concurrent(*p2)?;
                self.merge(runtime1, runtime2)?;
                Ok(())
            }

            Term::Replicate(process) => {
                if !self.linear_env.is_empty() {
                    return Err(Box::new(CannotReplicate));
                }
                let clone = *process.clone();
                self.eval_concurrent(*process)?;
                self.eval_concurrent(clone)?;
                Ok(())
            }

            _ => {
                let mut process = Process::new(term);
                let (_, _) = eval_game(&mut process, &mut self.arena)?;
                self.track_linear_resources(&process.clone())?;
                self.processes.push(process);
                Ok(())
            }
        }
    }

    fn split_linear_env(&self) -> Result<(LinearEnv, LinearEnv), Box<dyn Error>> {
        let mut left = LinearEnv::new();
        let mut right = LinearEnv::new();

        for (i, (name, (val, used))) in self.linear_env.clone().values.into_iter().enumerate() {
            if i % 2 == 0 {
                left.insert(name.clone(), (val.clone(), used));
            } else {
                right.insert(name.clone(), (val.clone(), used));
            }
        }

        Ok((left, right))
    }

    fn check_linearity(&self) -> Result<(), Box<dyn Error>> {
        if !self.linear_env.is_empty() {
            return Err(Box::new(EnvNotEmpty(self.linear_env.clone())));
        }
        Ok(())
    }

    fn track_linear_resources(&mut self, process: &Process) -> Result<(), Box<dyn Error>> {
        for scope in process.env.iter().rev() {
            for (name, value) in scope {
                if let Value::Channel(_) = value {
                    if self.linear_env.is_used(name) {
                        return Err(Box::new(ChannelAlreadyUsed(name.clone())));
                    } else {
                        self.linear_env.insert(name.clone(), (value.clone(), true));
                    }
                }
            }
        }
        Ok(())
    }

    fn merge_linear_envs(
        &mut self,
        env1: LinearEnv,
        env2: LinearEnv,
    ) -> Result<(), Box<dyn Error>> {
        for (name, (_, used)) in env1.values.iter().chain(env2.values.iter()) {
            if !used {
                return Err(Box::new(ChannelUnused(name.clone())));
            }
        }

        let mut merged = LinearEnv::new();
        for (name, (val, used)) in env1.values.into_iter().chain(env2.values.into_iter()) {
            merged.insert(name.clone(), (val.clone(), used));
        }

        self.linear_env = merged;
        Ok(())
    }

    fn merge(
        &mut self,
        mut runtime1: Runtime,
        mut runtime2: Runtime,
    ) -> Result<(), Box<dyn Error>> {
        runtime1.check_linearity()?;
        runtime2.check_linearity()?;

        for (name, chan) in runtime1.channels.drain() {
            self.channels.entry(name).or_insert(chan);
        }
        for (name, chan) in runtime2.channels.drain() {
            self.channels.entry(name).or_insert(chan);
        }

        self.processes.extend(runtime1.processes);
        self.processes.extend(runtime2.processes);

        Ok(())
    }

    fn eval_pure(&mut self, term: Term) -> Result<Value, Box<dyn Error>> {
        let mut dummy = Process::new(term);
        let (val, _) = eval_game(&mut dummy, &mut self.arena)?;
        Ok(val)
    }

    pub fn execute(&mut self) -> Result<Value, Box<dyn Error>> {
        while !self.processes.is_empty() {
            let mut process = self.processes.remove(0);

            let (result, new_arena) = eval_game(&mut process, &mut self.arena)?;

            match process.term {
                Term::Parallel(_, _) => self.handle_parallel(process)?,
                Term::Link(_, _) => self.handle_link(process)?,
                _ => self.handle_final_result(process, result)?
            }

            self.arena = new_arena;
        }

        self.verify_final_state()?;
        Ok(Value::Unit)
    }

    fn handle_parallel(&mut self, process: Process) -> Result<(), Box<dyn Error>> {
        let (left, right) = process.split_parallel()?;
        self.processes.push(left);
        self.processes.push(right);
        Ok(())
    }

    fn verify_final_state(&self) -> Result<(), Box<dyn Error>> {
        for (name, (_, used)) in &self.linear_env.values {
            if !used {
                return Err(Box::new(ChannelUnused(name.clone())));
            }
        }

        for channel in self.channels.values() {
            if !channel.borrow().queue.is_empty() {
                return Err(Box::new(ChannelPending(channel.borrow().name.clone())));
            }
        }

        Ok(())
    }

    fn validate_step(self, process: &Process, channel: &Rc<RefCell<ChannelInternal>>) -> Result<(), Box<dyn Error>> {
        if channel.borrow().restricted && self.linear_env.is_used(&channel.borrow().name) {
            return Err(Box::new(ChannelAlreadyUsed(
                channel.borrow().name.clone(),
            )));
        }

        if let Some(action) = process.current_session_action() {
            if !channel.borrow().machine.current.is_dual_of(&action) {
                return Err(Box::new(DualityMismatch(
                    channel.borrow().machine.current.clone(),
                    action.clone(),
                )));
            }
        }

        if let Some((current_node, parent_node)) = process.get_arena_nodes() {
            self.arena.validate_justification(current_node, Some(parent_node))?; 
        }

        Ok(())
    }
}
