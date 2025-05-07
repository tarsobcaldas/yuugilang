use crate::{
    channel::{ChannelInternal, SessionAction},
    error::{
        LinearError::{self, *},
        MemoryError::{self, *},
        SyntaxError::{self, *},
    },
};
use std::{
    cell::RefCell, collections::HashMap, error::Error, fmt::{Display, Formatter}, rc::Rc
};

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Unit,
    Int,
    Bool,
    Ref(Box<Type>),
    Function(Box<Type>, Box<Type>),
    Channel(Box<Type>),
    Linear(Box<Type>),
    Tensor(Box<Type>, Box<Type>),
    Par(Box<Type>, Box<Type>),
    With(Box<Type>, Box<Type>),
    Plus(Box<Type>, Box<Type>),
    OfCourse(Box<Type>),
    WhyNot(Box<Type>),
    Entails(Box<Type>, Box<Type>),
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
            Ref(t) => write!(f, "Ref<{}>", t),
            Function(t1, t2) => write!(f, "({} -> {})", t1, t2),
            Channel(t) => write!(f, "Channel<{}>", t),
            Linear(t) => write!(f, "Linear<{}>", t),
            Tensor(t1, t2) => write!(f, "({} ⊗ {})", t1, t2),
            Par(t1, t2) => write!(f, "({} ⅋ {})", t1, t2),
            With(t1, t2) => write!(f, "({} & {})", t1, t2),
            Plus(t1, t2) => write!(f, "({} ⊕  {})", t1, t2),
            OfCourse(t) => write!(f, "!{}", t),
            WhyNot(t) => write!(f, "?{}", t),
            Entails(t1, t2) => write!(f, "({} −∘ {})", t1, t2),
            Session(a) => write!(f, "Session({:?})", a),
            Rec(var, t) => write!(f, "rec {}. {}", var, t),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Unit,
    Var(String),
    Label(String),
    Lambda(String, Box<Term>),
    Int(i32),
    Address(usize),
    Bool(bool),
    Pair(Box<Value>, Box<Value>),
    OfCourse(Box<Value>),
    WhyNot(Box<Value>),
    Channel(Rc<RefCell<ChannelInternal>>),
    SessionChoice(String, Rc<RefCell<ChannelInternal>>),
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        use Value::*;
        match self {
            Var(name) => write!(f, "{}", name),
            Lambda(param, body) => write!(f, "λ {}. {}", param, body),
            Address(addr) => write!(f, "Addr({})", addr),
            Label(label) => write!(f, "Label({})", label),
            Int(i) => write!(f, "{}", i),
            Bool(b) => write!(f, "{}", b),
            Unit => write!(f, "()"),
            Pair(left, right) => write!(f, "({}, {})", left, right),
            OfCourse(value) => write!(f, "!{}", value),
            WhyNot(value) => write!(f, "?{}", value),
            Channel(internal) => write!(f, "Channel({})", internal.borrow().name),
            SessionChoice(label, internal) => {
                write!(
                    f,
                    "SessionChoice({}) on Channel({})",
                    label,
                    internal.borrow().name
                )
            }
        }
    }
}

impl Value {
    pub fn get_type(&self) -> Result<Type, SyntaxError> {
        use Value::*;
        match self {
            Var(name) => Err(UndefinedVariable(name.clone())),
            Lambda(_, _) => Ok(Type::Function(Box::new(Type::Unit), Box::new(Type::Unit))),
            Address(_) => Ok(Type::Ref(Box::new(Type::Unit))),
            Int(_) => Ok(Type::Int),
            Bool(_) => Ok(Type::Bool),
            Unit => Ok(Type::Unit),
            Channel(_) => Ok(Type::Channel(Box::new(Type::Unit))),
            _ => Ok(Type::Unit),
        }
    }

    pub fn get_session_type(&self) -> Option<SessionAction> {
        match self {
            Value::SessionChoice(_, channel) => Some(channel.borrow().machine.current.clone()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    Val(Value),
    App(Box<Term>, Box<Term>),
    Fix(String, Box<Term>),
    Bottom,
    If(Box<Term>, Box<Term>, Box<Term>),
    Add(Box<Term>, Box<Term>),
    Equal(Box<Term>, Box<Term>),
    Get(Box<Term>),
    Set(Box<Term>, Box<Term>),
    Ref(Box<Term>),
    NewChannel(String, Box<Term>),
    Send(Box<Term>, Box<Term>),
    Receive(Box<Term>, String, Box<Term>),
    Parallel(Box<Term>, Box<Term>),
    Replicate(Box<Term>),
    Select(Box<Term>, Value, Box<Term>),
    Offer(Box<Term>, Vec<(Value, Box<Term>)>),
    Rec(String, Box<Term>),
    Link(Box<Term>, Box<Term>),
    TensorPair(Box<Term>, Box<Term>),
    Split(Box<Term>, Box<Term>),
    Merge(Box<Term>, Box<Term>),
    Seq(Box<Term>, Box<Term>),
    Promote(Box<Term>),
    Derelict(Box<Term>),
}

impl Display for Term {
    fn fmt(&self, fmt: &mut Formatter<'_>) -> std::fmt::Result {
        use Term::*;
        match self {
            Val(v) => write!(fmt, "{}", v),
            App(t1, t2) => write!(fmt, "apply ({}) ({})", t1, t2),
            Fix(var, body) => write!(fmt, "fix {} ({})", var, body),
            Bottom => write!(fmt, "⊥"),
            If(cond, t, f) => write!(fmt, "if ({}) then ({}) else ({})", cond, t, f),
            Add(lhs, rhs) => write!(fmt, "({}) + ({})", lhs, rhs),
            Equal(lhs, rhs) => write!(fmt, "({}) == ({})", lhs, rhs),
            Get(t) => write!(fmt, "get ({})", t),
            Set(t1, t2) => write!(fmt, "set ({}) ({})", t1, t2),
            Ref(t) => write!(fmt, "ref ({})", t),
            NewChannel(name, body) => write!(fmt, "new ({}) ({})", name, body),
            Send(t1, t2) => write!(fmt, "({}) !> ({})", t1, t2),
            Receive(t1, name, body) => write!(fmt, "({}) <({})> ({})", t1, name, body),
            Parallel(t1, t2) => write!(fmt, "({}) || ({})", t1, t2),
            Replicate(t) => write!(fmt, "repl({})", t),
            Select(channel, label, body) => {
                write!(fmt, "select {} on {} in {}", label, channel, body)
            }
            Offer(channel, branches) => {
                let branches_str = branches
                    .iter()
                    .map(|(val, term)| format!("{} => {}", val, term))
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(fmt, "offer {} {{ {} }}", channel, branches_str)
            }
            Rec(name, body) => write!(fmt, "rec {} ({})", name.clone(), body),
            Link(t1, t2) => write!(fmt, "{} <-> {}", t1, t2),
            TensorPair(t1, t2) => write!(fmt, "{} ⊗  {}", t1, t2),
            Split(t1, t2) => write!(fmt, "({}.{})", t1, t2),
            Merge(t1, t2) => write!(fmt, "({} ⅋ {})", t1, t2),
            Seq(t1, t2) => write!(fmt, "({}; {})", t1, t2),
            Promote(t) => write!(fmt, "!{}", t),
            Derelict(t) => write!(fmt, "{}", t),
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

#[derive(Debug, Clone, Default)]
pub struct TypeEnv {
    pub variables: HashMap<String, Type>,
    pub channels: HashMap<String, Type>,
}

impl TypeEnv {
    pub fn new() -> Self {
        TypeEnv {
            variables: HashMap::new(),
            channels: HashMap::new(),
        }
    }

    pub fn get_type(&self, name: &str) -> Option<Type> {
        self.variables
            .get(name)
            .or_else(|| self.channels.get(name))
            .cloned()
    }

    pub fn mark_linear(&mut self, name: &str) {
        if let Some(t) = self.variables.get_mut(name) {
            *t = Type::Linear(Box::new(t.clone()));
        }
        if let Some(t) = self.channels.get_mut(name) {
            *t = Type::Linear(Box::new(t.clone()));
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LinearEnv {
    pub values: HashMap<String, (Value, bool)>,
}

impl LinearEnv {
    pub fn new() -> Self {
        LinearEnv {
            values: HashMap::new(),
        }
    }

    pub fn use_var(&mut self, name: &str) -> Value {
        let (val, used) = self.values.get_mut(name).unwrap();
        if *used {
            panic!("Variable {} is used more than once!", name);
        }
        *used = true;
        val.clone()
    }

    pub fn check_unused(&self) {
        for (name, (_, used)) in &self.values {
            if !used {
                panic!("Variable {} is unused!", name);
            }
        }
    }

    pub fn split(&self) -> Result<(LinearEnv, LinearEnv), Box<dyn Error>> {
        let mut left = LinearEnv::new();
        let mut right = LinearEnv::new();

        for (name, (value, used)) in &self.values {
            if *used {
                return Err(Box::new(IncorrectUses(name.clone())));
            }

            if let Value::Pair(v1, v2) = value {
                left.insert(format!("{}.left", name), (*v1.clone(), false));
                right.insert(format!("{}.right", name), (*v2.clone(), false));
            } else {
                return Err(Box::new(InvalidSplit(value.clone())));
            }
        }

        Ok((left, right))
    }

    pub fn is_used(&self, name: &str) -> bool {
        self.values.get(name).is_some_and(|(_, used)| *used)
    }

    pub fn insert(&mut self, name: String, value: (Value, bool)) {
        self.values.insert(name, value);
    }

    pub fn remove(&mut self, name: &str) {
        self.values.remove(name);
    }

    pub fn is_linear(&self, name: &str) -> bool {
        self.values.get(name).is_some_and(|(_, used)| *used)
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }
}
