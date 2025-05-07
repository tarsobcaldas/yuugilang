use crate::channel::ChannelInternal;
use crate::error::{ArenaError::{self,*}, SyntaxError::*};
use crate::runtime::Process;
use crate::syntax::{Env, Memory, insert_at_new_scope, insert_split, insert_var, lookup_var};
use crate::syntax::{Term, Value};
use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;

pub fn eval_pure(term: Term, env: &Env, memory: &mut Memory) -> Result<Value, Box<dyn Error>> {
    match term {
        Term::Val(v) => match v {
            Value::Var(name) => {
                let var = lookup_var(env, &name);
                if let Some(var) = var {
                    Ok(var)
                } else {
                    Err(Box::new(UndefinedVariable(name)))
                }
            }
            Value::Lambda(param, body) => Ok(Value::Lambda(param, body)),
            Value::Int(i) => Ok(Value::Int(i)),
            Value::Bool(b) => Ok(Value::Bool(b)),
            Value::Channel(internal) => Ok(Value::Channel(internal)),
            Value::Unit => Ok(Value::Unit),
            Value::Address(addr) => Ok(Value::Address(addr)),
            _ => Err(Box::new(UnsportedValueType)),
        },

        Term::App(f, arg) => {
            let f_val = eval_pure(*f, env, memory)?;
            let arg_val = eval_pure(*arg, env, memory)?;
            match f_val {
                Value::Lambda(param, body) => {
                    let mut new_env = env.clone();
                    insert_at_new_scope(&mut new_env, param, arg_val);
                    eval_pure(*body, &new_env, memory)
                }
                _ => Err(Box::new(ExpectedFunction)),
            }
        }

        Term::Fix(var, body) => {
            let mut new_env = env.clone();
            let f = Value::Lambda(var.clone(), Box::new(*body.clone()));
            insert_var(&mut new_env, var.clone(), f);
            eval_pure(*body, &new_env, memory)
        }

        Term::If(cond, t, f) => {
            let cond_val = eval_pure(*cond, env, memory)?;
            match cond_val {
                Value::Bool(true) => eval_pure(*t, env, memory),
                Value::Bool(false) => eval_pure(*f, env, memory),
                _ => Err(Box::new(ExpectedBoolean)),
            }
        }

        Term::Add(lhs, rhs) => {
            let lhs_val = eval_pure(*lhs, env, memory)?;
            let rhs_val = eval_pure(*rhs, env, memory)?;
            match (lhs_val, rhs_val) {
                (Value::Int(l), Value::Int(r)) => Ok(Value::Int(l + r)),
                _ => Err(Box::new(ExpectedInteger)),
            }
        }

        Term::Equal(lhs, rhs) => {
            let lhs_val = eval_pure(*lhs, env, memory)?;
            let rhs_val = eval_pure(*rhs, env, memory)?;
            Ok(Value::Bool(lhs_val == rhs_val))
        }

        Term::Ref(t) => {
            let t_val = eval_pure(*t, env, memory)?;
            let addr = memory.alloc(t_val);
            Ok(Value::Address(addr))
        }

        Term::Get(t) => {
            let addr_val = eval_pure(*t, env, memory)?;
            if let Value::Address(addr) = addr_val {
                let value = memory.get(addr)?.clone();
                Ok(value)
            } else {
                Err(Box::new(ExpectedReference))
            }
        }

        Term::Set(t1, t2) => {
            let addr_val = eval_pure(*t1, env, memory)?;
            if let Value::Address(addr) = addr_val {
                let value = eval_pure(*t2, env, memory)?;
                memory.set(addr, value.clone())?;
                Ok(value)
            } else {
                Err(Box::new(ExpectedReference))
            }
        }

        Term::TensorPair(a, b) => {
            let a_val = eval_pure(*a, env, memory)?;
            let b_val = eval_pure(*b, env, memory)?;
            Ok(Value::Pair(Box::new(a_val), Box::new(b_val)))
        }

        Term::Promote(term) => {
            let val = eval_pure(*term, env, memory)?;
            Ok(Value::OfCourse(Box::new(val)))
        }

        Term::Derelict(term) => {
            let val = eval_pure(*term, env, memory)?;
            if let Value::OfCourse(content) = val {
                Ok(*content)
            } else {
                Err(Box::new(ExpectedExponential))
            }
        }

        Term::Bottom => Ok(Value::Unit),

        _ => Err(Box::new(NonPure)),
    }
}

pub fn eval_game(
    process: &mut Process,
    arena: &mut Arena,
) -> Result<(Value, Arena), Box<dyn Error>> {
    let term = process.term.clone();
    let mut memory = process.memory.clone();
    match term {
        Term::Val(_) | Term::Ref(_) | Term::Get(_) => {
            let value = eval_pure(term, &process.env, &mut memory)?;
            Ok((value, arena.clone()))
        }

        Term::App(_, _)
        | Term::Fix(_, _)
        | Term::Set(_, _)
        | Term::Add(_, _)
        | Term::Equal(_, _) => {
            let value = eval_pure(term, &process.env, &mut memory)?;
            Ok((value, arena.clone()))
        }

        Term::If(_, _, _) => {
            let value = eval_pure(term, &process.env, &mut memory)?;
            Ok((value, arena.clone()))
        }

        Term::Bottom => Ok((Value::Unit, arena.clone())),

        Term::NewChannel(name, body) => {
            let fresh_name = format!("ν {}", name);
            let node_id = arena.add_node(
                Event::NewChannel(fresh_name.clone()),
                Player::Proponent,
                process.causal_context.last().copied(),
            );
            process.current_node = Some(node_id);
            let internal = ChannelInternal::restricted(&fresh_name, node_id);
            let channel = Value::Channel(Rc::new(RefCell::new(internal)));
            let mut new_process = process.with_causal_node(node_id);
            insert_var(&mut new_process.env, name.clone(), channel.clone());
            new_process.term = *body;
            eval_game(&mut new_process, arena)
        }

        Term::Send(channel, message) => {
            let channel_val = eval_pure(*channel, &process.env, &mut memory)?;
            let message_val = eval_pure(*message, &process.env, &mut memory)?;
            if let Value::Channel(channel) = channel_val {
                let send_node = arena.add_node(
                    Event::Send(channel.borrow().name.clone()),
                    Player::Proponent,
                    process.causal_context.last().copied(),
                );
                channel.borrow_mut().send(message_val)?;
                channel.borrow_mut().last_send_node = Some(send_node);
                Ok((Value::Unit, arena.clone()))
            } else {
                Err(Box::new(ExpectedChannel))
            }
        }

        Term::Receive(name, var, body) => {
            let channel_val = eval_pure(*name, &process.env, &mut memory)?;
            if let Value::Channel(channel) = channel_val {
                let value = channel.borrow_mut().receive()?;
                let send_node = channel.borrow().last_send_node.unwrap();
                let receive_node = arena.add_node(
                    Event::Receive(channel.borrow().name.clone()),
                    Player::Opponent,
                    Some(send_node),
                );
                channel.borrow_mut().last_receive_node = Some(receive_node);
                let mut new_process = process.with_causal_node(receive_node);
                insert_var(&mut new_process.env, var.clone(), value);
                new_process.term = *body;
                eval_game(&mut new_process, arena)
            } else {
                Err(Box::new(ExpectedChannel))
            }
        }

        Term::Parallel(p1, p2) => {
            let mut p1_process = process.with_term(*p1);
            let (_, mut arena_p1) = eval_game(&mut p1_process, arena)?;

            let mut p2_process = process.with_term(*p2);
            let (_, arena_p2) = eval_game(&mut p2_process, &mut arena_p1)?;

            let mut merged_arena = arena_p2.merge(&arena_p2);
            merged_arena.add_node(Event::Join, Player::Proponent, None);
            Ok((Value::Unit, merged_arena))
        }

        Term::Replicate(proc) => {
            let mut p1 = process.with_term(*proc.clone());
            let (_, mut arena1) = eval_game(&mut p1, arena)?;

            let mut p2 = process.with_term(*proc.clone());
            let (v2, arena2) = eval_game(&mut p2, &mut arena1)?;

            let merged = arena1.merge(&arena2);
            Ok((v2, merged))
        }

        Term::Select(chan, label, continuation) => {
            let channel = eval_pure(*chan, &process.env, &mut memory)?;
            if let Value::Channel(channel) = channel {
                let node_id = arena.add_node(
                    Event::Select(channel.borrow().name.clone()),
                    Player::Proponent,
                    process.causal_context.last().copied(),
                );
                process.causal_context.push(node_id);
                ChannelInternal::handle_select(&channel, label, *continuation, process)?;
                return eval_game(process, arena);
            }
            Err(Box::new(ExpectedChannel))
        }

        Term::Offer(channel_term, branches) => {
            let channel = eval_pure(*channel_term, &process.env, &mut memory)?;
            if let Value::Channel(channel) = channel {
                let node_id = arena.add_node(
                    Event::Offer(channel.borrow().name.clone()),
                    Player::Opponent,
                    process.causal_context.last().copied(),
                );
                process.causal_context.push(node_id);
                let _choice = ChannelInternal::handle_offer(&channel, branches, process)?;
                return eval_game(process, arena);
            }
            Err(Box::new(ExpectedChannel))
        }

        Term::Link(chan1, chan2) => {
            let c1 = match eval_pure(*chan1, &process.env, &mut memory)? {
                Value::Channel(rc) => rc,
                _ => return Err(Box::new(ExpectedChannel)),
            };
            let c2 = match eval_pure(*chan2, &process.env, &mut memory)? {
                Value::Channel(rc) => rc,
                _ => return Err(Box::new(ExpectedChannel)),
            };
            arena.add_node(
                Event::Link(
                    c1.borrow().name.clone(),
                    c2.borrow().name.clone(),
                ),
                Player::Proponent,
                process.causal_context.last().copied(),
            );

            ChannelInternal::link_channels(&c1, &c2)?;
            Ok((Value::Unit, arena.clone()))
        }

        Term::Split(pair, cont) => {
            let pair_val = eval_pure(*pair, &process.env, &mut memory)?;

            if let Value::Pair(v1, v2) = pair_val {
                arena.add_node(
                    Event::Split,
                    Player::Proponent,
                    process.causal_context.last().copied(),
                );
                let mut new_env = process.env.clone();
                insert_split(&mut new_env, *v1, *v2);
                let mut new_process = Process {
                    env: new_env,
                    term: *cont,
                    ..process.clone()
                };
                eval_game(&mut new_process, arena)
            } else {
                Err(Box::new(ExpectedPair))
            }
        }

        Term::Rec(var, body) => {
            let rec_node = arena.add_node(
                Event::RecUnfold,
                Player::Proponent,
                process.causal_context.last().copied(),
            );
            let rec_term = Term::Rec(var.clone(), body.clone());
            let value = eval_pure(rec_term.clone(), &process.env, &mut memory)?;
            let mut new_process = process.with_causal_node(rec_node);
            insert_var(&mut new_process.env, var.clone(), value);
            new_process.term = *body;
            eval_game(&mut new_process, arena)
        }

        Term::Seq(t1, t2) => {
            let (_, mut arena_t1) = eval_game(&mut process.clone().with_term(*t1), arena)?;
            let (result, arena_t2) = eval_game(&mut process.clone().with_term(*t2), &mut arena_t1)?;
            Ok((result, arena_t2))
        }

        Term::Promote(term) => {
            let node_id = arena.add_node(
                Event::Promote,
                Player::Proponent,
                process.causal_context.last().copied(),
            );
            process.causal_context.push(node_id);
            let value = eval_pure(*term, &process.env, &mut memory)?;
            Ok((Value::OfCourse(Box::new(value)), arena.clone()))
        }

        Term::Derelict(term) => {
            let node_id = arena.add_node(
                Event::Derelict,
                Player::Proponent,
                process.causal_context.last().copied(),
            );
            process.causal_context.push(node_id);
            let value = eval_pure(*term, &process.env, &mut memory)?;
            if let Value::OfCourse(content) = value {
                Ok((*content, arena.clone()))
            } else {
                Err(Box::new(ExpectedExponential))
            }
        }

        _ => todo!(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Player {
    Proponent,
    Opponent,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    NewChannel(String),
    Send(String),
    Receive(String),
    Select(String),
    Offer(String),
    Link(String, String),
    Join,
    Split,
    RecUnfold,
    Promote,
    Derelict,
}

impl From<Event> for String {
    fn from(val: Event) -> Self {
        match val {
            NewChannel(name) => format!("new_channel@{}", name),
            Send(name) => format!("send@{}", name),
            Receive(name) => format!("receive@{}", name),
            Select(name) => format!("select@{}", name),
            Offer(name) => format!("offer@{}", name),
            Link(c1, c2) => format!("link@{}-{}", c1, c2),
            Join => "join".to_string(),
            Split => "split".to_string(),
            RecUnfold => "rec_unfold".to_string(),
            Promote => "promote".to_string(),
            Derelict => "derelict".to_string(),
        }
    }
}

impl std::fmt::Display for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let moves = String::from(self.clone());
        write!(f, "{}", moves)
    }
}



pub type Events = Vec<Event>;

#[derive(Debug, Clone)]
pub struct DAGNode {
    pub id: usize,
    pub event: Event,
    pub player: Player,
    pub justification: Option<usize>,
    pub children: Vec<usize>,
}

impl DAGNode {
    pub fn new(id: usize, event: Event, player: Player, justification: Option<usize>) -> Self {
        DAGNode {
            id,
            event,
            player,
            justification,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Arena {
    pub nodes: Vec<DAGNode>,
    pub edges: Vec<(usize, usize)>,
}

impl Arena {
    pub fn new() -> Self {
        Arena {
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }

    pub fn add_node(&mut self, event: Event, player: Player, parent: Option<usize>) -> usize {
        let id = self.nodes.len();
        let node = DAGNode::new(id, event.clone(), player.clone(), parent);
        self.nodes.push(node);
        if let Some(parent_id) = parent {
            self.edges.push((parent_id, id));
            self.nodes[parent_id].children.push(id);
        }
        id
    }

    pub fn to_dot(&self) -> String {
        let mut dot = String::from("digraph Arena {\n");
        for node in &self.nodes {
            let label = format!("{:?} ({:?})", node.event, node.player);
            dot.push_str(&format!("    {} [label=\"{}\"];\n", node.id, label));
        }
        for (from, to) in &self.edges {
            dot.push_str(&format!("    {} -> {};\n", from, to));
        }
        dot.push_str("}\n");
        dot
    }

    pub fn merge(&self, other: &Arena) -> Self {
        let mut merged = Arena::new();
        let self_len = self.nodes.len();

        for node in &self.nodes {
            merged.nodes.push(DAGNode {
                id: merged.nodes.len(),
                event: node.event.clone(),
                player: node.player.clone(),
                justification: node.justification,
                children: node.children.to_vec(),
            })
        }

        for node in &other.nodes {
            let adjusted_justification = node.justification.map(|id| self_len + id);
            let adjusted_children = node.children.iter().map(|c| self_len + c).collect();
            merged.nodes.push(DAGNode {
                id: merged.nodes.len(),
                event: node.event.clone(),
                player: node.player.clone(),
                justification: adjusted_justification,
                children: adjusted_children,
            });
        }

        merged.edges = self.edges.clone();
        merged.edges.extend(
            other
                .edges
                .iter()
                .map(|&(from, to)| (self_len + from, self_len + to)),
        );

        merged
    }

    pub fn validate_justification(&self, node_id: usize, parent_id: Option<usize>) -> Result<(), ArenaError> {
        let node = self.nodes.get(node_id).ok_or(InvalidNode(node_id))?;

        match (node.justification, parent_id) {
            (Some(expected), Some(actual)) if expected == actual => Ok(()),
            (None, None) => Ok(()),
            _ => Err(InvalidJustification),
        }?;

        if let Some(parent_id) = parent_id {
            let parent = self.nodes.get(parent_id).ok_or(InvalidNode(parent_id))?;

            match (&parent.player, &node.player) {
                (Player::Proponent, Player::Opponent) |
                (Player::Opponent, Player::Proponent) => Ok(()),
                _ => Err(InvalidPlayerSequence)
            };
        }

        if let Some(parent_id) = parent_id {
            let parent = &self.nodes[parent_id];
            if !parent.children.contains(&node_id) {
                return Err(OrphanNode(node_id));
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{channel::{ProtocolMachine, SessionAction}, syntax::Type};

    use super::*;
    use std::rc::Rc;

    fn create_test_arena() -> Arena {
        let mut arena = Arena::new();
        arena.add_node(
            Event::NewChannel("test".into()),
            Player::Proponent,
            None,
        );
        arena
    }

    fn basic_protocol() -> ProtocolMachine {
        ProtocolMachine::new(SessionAction::Split(Box::new(
            SessionAction::Send(Type::Int)),
            Box::new(SessionAction::Receive(Type::Int)),
        ))
    }

    #[test]
    fn test_arena_merge() {
        let arena1 = create_test_arena();
        let arena2 = create_test_arena();

        let merged_arena = arena1.merge(&arena2);

        assert_eq!(merged_arena.nodes.len(), 2);
        assert!(merged_arena.edges.is_empty());
    }
}
