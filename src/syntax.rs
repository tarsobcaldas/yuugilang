use crate::{
    channel::{ChannelInternal, SessionAction},
    error::MemoryError::{self, *},
};
use std::{
    collections::HashMap,
    fmt::{Display, Formatter},
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Unit,
    Int,
    Bool,
    RefType(Box<Type>),
    Function(Box<Type>, Box<Type>),
    Channel(Box<Type>),
    Session(Box<SessionAction>),
    Rec(String, Box<Type>),
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use Type::*;
        match self {
            Unit => write!(f, "0"),
            Int => write!(f, "Int"),
            Bool => write!(f, "Bool"),
            RefType(t) => write!(f, "Ref<{t}>"),
            Function(t1, t2) => write!(f, "({t1} -> {t2})"),
            Channel(t) => write!(f, "Channel<{t}>"),
            Session(a) => write!(f, "Session({a:?})"),
            Rec(var, t) => write!(f, "rec {var}. {t}"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Value {
    Unit,
    Var(String),
    Lambda {
        name: Option<String>,
        param: String,
        param_type: Option<Type>,
        body: Box<CmlTerm>,
    },
    Int(i64),
    Address(usize),
    Bool(bool),
    Label(String),
    Channel(Arc<Mutex<ChannelInternal>>),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        use Value::*;
        match (self, other) {
            (Unit, Unit) => true,
            (Var(n1), Var(n2)) => n1 == n2,
            (
                Lambda {
                    name: s1,
                    param: p1,
                    param_type: t1,
                    body: b1,
                },
                Lambda {
                    name: s2,
                    param: p2,
                    param_type: t2,
                    body: b2,
                },
            ) => {
                if let (Some(t1), Some(t2)) = (t1, t2) {
                    s1 == s2 && p1 == p2 && t1 == t2 && b1 == b2
                } else {
                    s1 == s2 && p1 == p2 && b1 == b2
                }
            }
            (Int(i1), Int(i2)) => i1 == i2,
            (Address(a1), Address(a2)) => a1 == a2,
            (Bool(b1), Bool(b2)) => b1 == b2,
            (Label(l1), Label(l2)) => l1 == l2,
            (Channel(c1), Channel(c2)) => Arc::ptr_eq(c1, c2),
            _ => false,
        }
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        use Value::*;
        match self {
            Var(name) => write!(f, "{name}"),
            Lambda {
                name: self_name,
                param,
                param_type,
                body,
            } => {
                if let Some(t) = param_type {
                    write!(f, "(rec {self_name}. λ {param}: {t}. {body})")
                } else {
                    write!(f, "(rec {self_name}. λ {param}. {body})")
                }
            }
            Address(addr) => write!(f, "Addr({addr})"),
            Int(i) => write!(f, "{i}"),
            Bool(b) => write!(f, "{b}"),
            Unit => write!(f, "()"),
            Channel(internal) => write!(f, "Channel({})", internal.lock().unwrap().name),
            Label(label) => {
                write!(f, "Label({label})",)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CmlTerm {
    Bottom,
    Val(Value),
    App(Box<CmlTerm>, Box<CmlTerm>),
    Fix(String, Option<(Type, Type)>, Box<CmlTerm>),
    If(Box<CmlTerm>, Box<CmlTerm>, Box<CmlTerm>),
    Add(Box<CmlTerm>, Box<CmlTerm>),
    Equal(Box<CmlTerm>, Box<CmlTerm>),
    Get(Box<CmlTerm>),
    Set(Box<CmlTerm>, Box<CmlTerm>),
    Ref(Box<CmlTerm>),
    Annot(Box<CmlTerm>, Type),
}

#[derive(Debug, Clone, PartialEq)]
pub enum SessionTerm {
    NewChannel(String, Option<SessionAction>, Box<SessionTerm>),
    Send(CmlTerm, CmlTerm, Box<SessionTerm>),
    Receive(CmlTerm, String, Box<SessionTerm>),
    Select(CmlTerm, CmlTerm, Box<SessionTerm>),
    Offer(CmlTerm, Vec<(CmlTerm, Box<SessionTerm>)>),
    Parallel(Box<SessionTerm>, Box<SessionTerm>),
    SVar(String),
    Replicate(Box<SessionTerm>),
    Rec(String, Box<SessionTerm>),
    Link(CmlTerm, CmlTerm, Box<SessionTerm>),
    End,
}

impl Display for CmlTerm {
    fn fmt(&self, fmt: &mut Formatter<'_>) -> std::fmt::Result {
        use CmlTerm::*;
        match self {
            Val(v) => write!(fmt, "{v}"),
            App(t1, t2) => write!(fmt, "apply ({t1}) ({t2})"),
            Fix(var, opt_type, body) => {
                if let Some((param_type, ret_type)) = opt_type {
                    write!(fmt, "fix {var}: ({param_type} -> {ret_type}). ({body})")
                } else {
                    write!(fmt, "fix {var}. ({body})")
                }
            }
            Bottom => write!(fmt, "⊥"),
            If(cond, t, f) => write!(fmt, "if ({cond}) then ({t}) else ({f})"),
            Add(lhs, rhs) => write!(fmt, "({lhs}) + ({rhs})"),
            Equal(lhs, rhs) => write!(fmt, "({lhs}) == ({rhs})"),
            Get(t) => write!(fmt, "get ({t})"),
            Set(t1, t2) => write!(fmt, "set ({t1}) ({t2})"),
            Ref(t) => write!(fmt, "ref ({t})"),
            Annot(t, ty) => write!(fmt, "({t} : {ty})"),
        }
    }
}

impl Display for SessionTerm {
    fn fmt(&self, fmt: &mut Formatter<'_>) -> std::fmt::Result {
        use SessionTerm::*;
        match self {
            NewChannel(name, opt_sa, body) => {
                if let Some(sa) = opt_sa {
                    write!(fmt, "new {name}: {sa} in {body}")
                } else {
                    write!(fmt, "new {name} in {body}")
                }
            }
            Send(t1, t2, cont) => write!(fmt, "({t1}) !> ({t2}).{cont}"),
            Receive(t1, name, cont) => write!(fmt, "({t1}) <({name})>.{cont}"),
            Parallel(t1, t2) => write!(fmt, "({t1}) || ({t2})"),
            Replicate(t) => write!(fmt, "repl({t})"),
            Select(channel, label, cont) => {
                write!(fmt, "select {label} on {channel}.{cont}")
            }
            Offer(channel, branches) => {
                let branches_str = branches
                    .iter()
                    .map(|(val, term)| format!("{val} => {term}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(fmt, "offer {channel} {{ {branches_str} }}")
            }
            SVar(name) => write!(fmt, "{name}"),
            Rec(name, body) => write!(fmt, "rec {} ({})", name.clone(), body),
            Link(t1, t2, cont) => write!(fmt, "{t1} <-> {t2}.{cont}"),
            End => write!(fmt, "0"),
        }
    }
}

pub type Env = Vec<HashMap<String, Value>>;

pub fn lookup_var(env: &Env, name: &str) -> Option<Value> {
    for scope in env.iter().rev() {
        if let Some(val) = scope.get(name) {
            return Some(val.clone());
        }
    }
    None
}

pub fn insert_at_new_scope(env: &mut Env, name: String, value: Value) {
    env.push(HashMap::new());
    env.last_mut().unwrap().insert(name, value);
}

pub fn insert_var(env: &mut Env, name: String, value: Value) {
    if let Some(scope) = env.last_mut() {
        scope.insert(name, value);
    } else {
        insert_at_new_scope(env, name, value);
    }
}

pub fn insert_split(env: &mut Env, v1: Value, v2: Value) {
    env.push(HashMap::new());
    env.last_mut().unwrap().insert("_left".into(), v1);
    env.last_mut().unwrap().insert("_right".into(), v2);
}

#[derive(Debug, Clone, Default)]
pub struct Memory {
    pub heap: Vec<Value>,
}

impl Memory {
    pub fn new() -> Self {
        Memory { heap: Vec::new() }
    }

    pub fn alloc(&mut self, value: Value) -> usize {
        self.heap.push(value);
        self.heap.len() - 1
    }

    pub fn get(&self, addr: usize) -> Result<&Value, MemoryError> {
        if addr >= self.heap.len() {
            return Err(AddressNotFound(addr));
        }
        Ok(&self.heap[addr])
    }

    pub fn set(&mut self, addr: usize, value: Value) -> Result<(), MemoryError> {
        if addr >= self.heap.len() {
            return Err(AddressNotFound(addr));
        }
        self.heap[addr] = value;
        Ok(())
    }
}
