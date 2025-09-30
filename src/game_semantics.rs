use crate::channel::ChannelInternal;
use crate::error::Anyhow;
use crate::error::{
    ArenaError::{self, *},
    SyntaxError::*,
    SessionError::*,
};
use crate::syntax::{
    CmlTerm, Env, Memory, SessionTerm, Value, insert_at_new_scope, insert_var, lookup_var,
};
use std::collections::HashMap;
use std::error::Error;
use std::sync::{Arc, Mutex};
use std::thread;

pub fn eval_pure(
    term: &CmlTerm,
    env: &Env,
    memory: &mut Memory,
) -> Result<Value, Box<dyn Error + Sync + Send>> {
    use CmlTerm::*;
    use Value::*;
    match term {
        Val(v) => match v {
            Var(name) => {
                let var = lookup_var(env, name);
                if let Some(var) = var {
                    Ok(var)
                } else {
                    Err(Box::new(UndefinedVariable(name.clone())))
                }
            }
            Lambda {
                name: self_name,
                param,
                param_type,
                body,
            } => Ok(Lambda {
                name: self_name.clone(),
                param: param.clone(),
                param_type: param_type.clone(),
                body: body.clone(),
            }),
            Int(i) => Ok(Int(*i)),
            Bool(b) => Ok(Bool(*b)),
            Channel(internal) => Ok(Channel(internal.clone())),
            Unit => Ok(Unit),
            Address(addr) => Ok(Address(*addr)),
            Label(label) => Ok(Label(label.clone())),
        },

        Annot(inner, _ty) => eval_pure(inner, env, memory),

        App(f, arg) => {
            let f_val = eval_pure(f, env, memory)?;
            let arg_val = eval_pure(arg, env, memory)?;
            if let Lambda { name, param, body, .. } = f_val {
                let mut new_env = env.clone();
                if let Some(self_name) = name {
                    let self_val = Lambda {
                        name: Some(self_name.clone()),
                        param: param.clone(),
                        param_type: None,
                        body: body.clone(),
                    };
                    insert_at_new_scope(&mut new_env, self_name, self_val);
                } else {
                    insert_at_new_scope(&mut new_env, param.clone(), arg_val.clone());
                }
                insert_var(&mut new_env, param.clone(), arg_val);
                eval_pure(&body, &new_env, memory)
            } else {
                Err(Box::new(ExpectedFunction))
            }
        }

        Fix(f, _annot, body) => match body.as_ref() {
            Val(Lambda{param, param_type, body, ..}) => Ok(Lambda {
                name: Some(f.clone()),
                param: param.clone(),
                param_type:  param_type.clone(),
                body: body.clone(),
            }),
            _ => Err(Box::new(ExpectedRecursiveLambda)),
        },

        If(cond, t, f) => {
            let cond_val = eval_pure(cond, env, memory)?;
            match cond_val {
                Bool(true) => eval_pure(t, env, memory),
                Bool(false) => eval_pure(f, env, memory),
                _ => Err(Box::new(ExpectedBoolean)),
            }
        }

        Add(lhs, rhs) => {
            let lhs_val = eval_pure(lhs, env, memory)?;
            let rhs_val = eval_pure(rhs, env, memory)?;
            match (lhs_val, rhs_val) {
                (Int(l), Int(r)) => Ok(Int(l + r)),
                _ => Err(Box::new(ExpectedInteger)),
            }
        }

        Equal(lhs, rhs) => {
            let lhs_val = eval_pure(lhs, env, memory)?;
            let rhs_val = eval_pure(rhs, env, memory)?;
            Ok(Bool(lhs_val == rhs_val))
        }

        Ref(t) => {
            let t_val = eval_pure(t, env, memory)?;
            let addr = memory.alloc(t_val);
            Ok(Address(addr))
        }

        Get(t) => {
            let addr_val = eval_pure(t, env, memory)?;
            if let Address(addr) = addr_val {
                let value = memory.get(addr)?.clone();
                Ok(value)
            } else {
                Err(Box::new(ExpectedReference))
            }
        }

        Set(t1, t2) => {
            let addr_val = eval_pure(t1, env, memory)?;
            if let Address(addr) = addr_val {
                let value = eval_pure(t2, env, memory)?;
                memory.set(addr, value.clone())?;
                Ok(value)
            } else {
                Err(Box::new(ExpectedReference))
            }
        }

        Bottom => Ok(Unit),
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
    RecUnfold,
    Join,
    End,
}

impl From<Event> for String {
    fn from(val: Event) -> Self {
        use Event::*;
        match val {
            NewChannel(name) => format!("new_channel@{}", name),
            Send(name) => format!("send@{}", name),
            Receive(name) => format!("receive@{}", name),
            Select(name) => format!("select@{}", name),
            Offer(name) => format!("offer@{}", name),
            Link(c1, c2) => format!("link@{}-{}", c1, c2),
            RecUnfold => "rec_unfold".to_string(),
            Join => "join".to_string(),
            End => "end".to_string(),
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

    pub fn validate_justification(
        &self,
        node_id: usize,
        parent_id: Option<usize>,
    ) -> Result<(), ArenaError> {
        let node = self.nodes.get(node_id).ok_or(InvalidNode(node_id))?;

        match (node.justification, parent_id) {
            (Some(expected), Some(actual)) if expected == actual => Ok(()),
            (None, None) => Ok(()),
            _ => Err(InvalidJustification),
        }?;

        if let Some(parent_id) = parent_id {
            let parent = self.nodes.get(parent_id).ok_or(InvalidNode(parent_id))?;

            let _ = match (&parent.player, &node.player) {
                (Player::Proponent, Player::Opponent) | (Player::Opponent, Player::Proponent) => {
                    Ok(())
                }
                _ => Err(InvalidPlayerSequence),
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

pub type SharedArena = Arc<Mutex<Arena>>;

#[inline]
fn add_node_sync(
    arena: &SharedArena,
    event: Event,
    player: Player,
    parent: Option<usize>,
) -> usize {
    let mut ar = arena.lock().unwrap();
    ar.add_node(event, player, parent)
}

#[derive(Debug, Clone)]
pub struct Process {
    pub term: SessionTerm,
    pub env: Env,
    pub memory: Memory,
    pub senv: HashMap<String, SessionTerm>,
    pub current_node: Option<usize>,
    pub causal_context: Vec<usize>,
    parallel_anchor: Option<usize>,
}

impl Process {
    pub fn new(term: SessionTerm) -> Self {
        Process {
            term,
            env: Env::new(),
            memory: Memory::new(),
            senv: HashMap::new(),
            current_node: None,
            causal_context: Vec::new(),
            parallel_anchor: None,
        }
    }

    pub fn with_causal_node(&self, node_id: usize) -> Self {
        let mut new_process = self.clone();
        new_process.causal_context.push(node_id);
        new_process.current_node = Some(node_id);
        new_process
    }

    pub fn with_term(&self, term: SessionTerm) -> Self {
        let mut new_process = self.clone();
        new_process.term = term;
        new_process
    }

    pub fn fork_for_parallel(&self, term: SessionTerm, parent: Option<usize>) -> Self {
        let mut process = Process {
            term,
            env: self.env.clone(),
            memory: self.memory.clone(),
            senv: self.senv.clone(),
            current_node: None,
            causal_context: Vec::new(),
            parallel_anchor: parent,
        };
        if let Some(p) = parent {
            process.causal_context.push(p);
        }
        process
    }

    #[inline]
    pub fn anchor_parent(&self) -> Option<usize> {
        self.parallel_anchor
    }

    pub fn get_arena_nodes(&self) -> Option<(usize, usize)> {
        match (self.current_node, self.causal_context.last()) {
            (Some(current), Some(parent)) => Some((current, *parent)),
            _ => None,
        }
    }
}

pub fn eval_game(
    process: &mut Process,
    arena: &SharedArena,
) -> Result<Value, Box<dyn Error + Send + Sync>> {
    let term = process.term.clone();
    let memory = &mut process.memory;
    match term {
        SessionTerm::NewChannel(name, opt_proto, body) => {
            let fresh_name = name.to_string();
            let parent = process.causal_context.last().copied();
            let node_id = add_node_sync(
                arena,
                Event::NewChannel(fresh_name.clone()),
                Player::Proponent,
                parent,
            );
            process.current_node = Some(node_id);

            let internal = match opt_proto.as_ref() {
                Some(s) => ChannelInternal::restricted_with_action(&fresh_name, s.clone(), node_id),
                None => ChannelInternal::restricted(&fresh_name, node_id),
            };
            let channel = Value::Channel(Arc::new(Mutex::new(internal)));

            let mut next = process.with_causal_node(node_id);
            insert_var(&mut next.env, name.clone(), channel.clone());
            next.term = *body;
            eval_game(&mut next, arena)
        }

        SessionTerm::Send(channel_term, message_term, cont) => {
            let channel_val = eval_pure(&channel_term, &process.env, memory)?;
            let message_val = eval_pure(&message_term, &process.env, memory)?;

            if let Value::Channel(arc_channel) = channel_val {
                let ch_name = { arc_channel.lock().unwrap().name.clone() };
                let parent = process.causal_context.last().copied();
                let node_id = add_node_sync(arena, Event::Send(ch_name), Player::Proponent, parent);

                ChannelInternal::send(&arc_channel, message_val)?;

                {
                    let mut c = arc_channel.lock().unwrap();
                    if let Some(peer_w) = &c.linked_to {
                        if let Some(peer) = peer_w.upgrade() {
                            peer.lock().unwrap().last_send_node = Some(node_id);
                        } else {
                            c.last_send_node = Some(node_id);
                        }
                    } else {
                        c.last_send_node = Some(node_id);
                    }
                }

                let mut next = process.with_causal_node(node_id);
                next.current_node = Some(node_id);

                next.term = *cont;
                return eval_game(&mut next, arena);
            }

            Err(Box::new(ExpectedChannel))
        }

        SessionTerm::Receive(channel_term, var, cont) => {
            let channel_val = eval_pure(&channel_term, &process.env, memory)?;

            if let Value::Channel(arc_channel) = channel_val {
                let value = ChannelInternal::receive(&arc_channel)?;

                let (ch_name, parent_send) = {
                    let guard = arc_channel.lock().unwrap();
                    (guard.name.clone(), guard.last_send_node)
                };

                let send_node = parent_send.ok_or_else(|| Box::new(MissingCausalParent))?;

                let node_id = add_node_sync(
                    arena,
                    Event::Receive(ch_name),
                    Player::Opponent,
                    Some(send_node),
                );

                {
                    arc_channel.lock().unwrap().last_receive_node = Some(node_id);
                }

                let mut next = process.with_causal_node(node_id);
                next.current_node = Some(node_id);

                insert_var(&mut next.env, var.clone(), value);
                next.term = *cont;
                return eval_game(&mut next, arena);
            }

            Err(Box::new(ExpectedChannel))
        }

        SessionTerm::Select(channel_term, label_term, cont) => {
            let channel_val = eval_pure(&channel_term, &process.env, memory)?;
            let label_val = eval_pure(&label_term, &process.env, memory)?;

            if let Value::Channel(arc_channel) = channel_val {
                let ch_name = { arc_channel.lock().unwrap().name.clone() };
                let parent = process.anchor_parent();
                let node_id =
                    add_node_sync(arena, Event::Select(ch_name), Player::Proponent, parent);
                let mut next = process.with_causal_node(node_id);

                ChannelInternal::handle_select(&arc_channel, label_val, *cont, &mut next)?;
                next.current_node = Some(node_id);

                return eval_game(&mut next, arena);
            }

            Err(Box::new(ExpectedChannel))
        }

        SessionTerm::Offer(channel_term, branches) => {
            let channel_val = eval_pure(&channel_term, &process.env, memory)?;

            if let Value::Channel(arc_channel) = channel_val {
                let ch_name = { arc_channel.lock().unwrap().name.clone() };
                let parent = process.anchor_parent();
                let node_id = add_node_sync(arena, Event::Offer(ch_name), Player::Opponent, parent);
                let mut next = process.with_causal_node(node_id);

                let mut payload_branches = Vec::with_capacity(branches.len());
                for (label, body) in branches {
                    let memory = &mut next.memory;
                    let label_val = eval_pure(&label, &next.env, memory)?;
                    payload_branches.push((label_val, *body));
                }

                let _chosen =
                    ChannelInternal::handle_offer(&arc_channel, payload_branches, &mut next)?;

                next.current_node = Some(node_id);
                return eval_game(&mut next, arena);
            }

            Err(Box::new(ExpectedChannel))
        }

        SessionTerm::Link(chan1_term, chan2_term, cont) => {
            let c1 = match eval_pure(&chan1_term, &process.env, memory)? {
                Value::Channel(i) => i,
                _ => return Err(Box::new(ExpectedChannel)),
            };
            let c2 = match eval_pure(&chan2_term, &process.env, memory)? {
                Value::Channel(i) => i,
                _ => return Err(Box::new(ExpectedChannel)),
            };

            let (name1, name2) = {
                let guard1 = c1.lock().unwrap();
                let guard2 = c2.lock().unwrap();
                (guard1.name.clone(), guard2.name.clone())
            };

            let parent = process.causal_context.last().copied();
            let node_id =
                add_node_sync(arena, Event::Link(name1, name2), Player::Proponent, parent);
            process.causal_context.push(node_id);
            process.parallel_anchor = Some(node_id);
            process.current_node = Some(node_id);

            ChannelInternal::link_channels(&c1, &c2)?;
            process.term = *cont;
            eval_game(process, arena)
        }

        SessionTerm::SVar(x) => {
            if let Some(t) = process.senv.get(&x).cloned() {
                process.term = t;
                eval_game(process, arena)
            } else {
                Err(Box::new(UndefinedSessionVar(x)))
            }
        }

        SessionTerm::Rec(var, body) => {
            let rec_node = add_node_sync(
                arena,
                Event::RecUnfold,
                Player::Proponent,
                process.causal_context.last().copied(),
            );
            let mut next = process.with_causal_node(rec_node);
            let rec_term = SessionTerm::Rec(var.clone(), body.clone());
            next.senv.insert(var.clone(), rec_term);
            next.current_node = Some(rec_node);

            next.term = *body;
            eval_game(&mut next, arena)
        }

        SessionTerm::Parallel(p1, p2) => {
            let parent = process.anchor_parent();

            let mut p1p = process.fork_for_parallel(*p1, parent);
            let mut p2p = process.fork_for_parallel(*p2, parent);

            let arena1 = Arc::clone(arena);
            let arena2 = Arc::clone(arena);

            thread::scope(|s| {
                let h1 = s.spawn(move || eval_game(&mut p1p, &arena1));
                let h2 = s.spawn(move || eval_game(&mut p2p, &arena2));

                let _r1 = h1
                    .join()
                    .map_err(|_| Anyhow("parallel thread 1 panicked"))??;
                let _r2 = h2
                    .join()
                    .map_err(|_| Anyhow("parallel thread 2 panicked"))??;

                add_node_sync(arena, Event::Join, Player::Proponent, parent);
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(Value::Unit)
            })
        }

        SessionTerm::Replicate(proc) => {
            let parent = process.causal_context.last().copied();

            let mut p1 = process.fork_for_parallel((*proc).clone(), parent);
            let mut p2 = process.fork_for_parallel((*proc).clone(), parent);

            let a1 = std::sync::Arc::clone(arena);
            let a2 = std::sync::Arc::clone(arena);

            std::thread::scope(|s| {
                let h1 = s.spawn(move || eval_game(&mut p1, &a1));
                let h2 = s.spawn(move || eval_game(&mut p2, &a2));

                let _v1 = h1
                    .join()
                    .map_err(|_| Anyhow("replicate thread 1 panicked"))??;
                let _v2 = h2
                    .join()
                    .map_err(|_| Anyhow("replicate thread 2 panicked"))??;

                add_node_sync(arena, Event::Join, Player::Proponent, parent);
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(Value::Unit)
            })
        }

        SessionTerm::End => {
            let parent = process.current_node;
            add_node_sync(
                arena,
                Event::End,
                Player::Proponent,
                parent
            );
            Ok(Value::Unit)
        }
    }
}
