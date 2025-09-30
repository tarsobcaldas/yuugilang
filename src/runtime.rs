use crate::channel::SessionAction;
use crate::error::{SessionError::*, SyntaxError::*};
use crate::game_semantics::{eval_game, Arena, Process, SharedArena};
use crate::syntax::{CmlTerm, SessionTerm, Type, Value};
use std::collections::HashMap;
use std::error::Error;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Default)]
pub struct TypeChecker {
    gamma: Vec<HashMap<String, Type>>,
    sigma: Vec<String>, // For session types
}

impl TypeChecker {
    pub fn new() -> Self {
        Self {
            gamma: vec![HashMap::new()],
            sigma: vec![HashMap::new()],
        }
    }

    fn gamma_push(&mut self) {
        self.gamma.push(HashMap::new());
    }

    fn gamma_pop(&mut self) {
        self.gamma.pop();
    }

    fn gamma_insert(&mut self, var: String, ty: Type) {
        self.gamma.last_mut().unwrap().insert(var, ty);
    }

    fn gamma_lookup(&self, x: &str) -> Option<Type> {
        for scope in self.gamma.iter().rev() {
            if let Some(ty) = scope.get(x) {
                return Some(ty.clone());
            }
        }
        None
    }

    fn sigma_push(&mut self) {
        self.sigma.push(HashMap::new());
    }

    fn sigma_pop(&mut self) {
        self.sigma.pop();
    }

    fn sigma_insert(&mut self, var: String, ty: Type) {
        self.sigma.last_mut().unwrap().insert(var, ty);
    }

    fn sigma_lookup(&self, x: &str) -> Option<Type> {
        for scope in self.sigma.iter().rev() {
            if let Some(ty) = scope.get(x) {
                return Some(ty.clone());
            }
        }
        None
    }

    pub fn cml(&mut self, term: &CmlTerm) -> Result<Type, Box<dyn Error>> {
        use CmlTerm::*;
        use Type::*;
        match term {
            Val(v) => match v {
                Value::Var(x) => self
                    .gamma_lookup(x)
                    .ok_or_else(|| Box::new(UndefinedVariable(x.clone())) as _),
                Value::Int(_) => Ok(Int),
                Value::Bool(_) => Ok(Bool),
                Value::Unit => Ok(Unit),
                Value::Channel(_) => Err(Box::new(ExpectedChannelType)),
                Value::Address(_) => Err(Box::new(AddressIsRuntimeOnly)),
                Value::Label(_) => Ok(Unit),
                Value::Lambda {
                    name: _,
                    param,
                    param_type,
                    body,
                } => {
                    let param_ty = param_type
                        .clone()
                        .ok_or_else(|| Box::new(MissingTypeAnnotation))?;
                    self.gamma_push();
                    self.gamma_insert(param.clone(), param_ty.clone());
                    let body_ty = self.cml(body)?;
                    self.gamma_pop();
                    Ok(Function(Box::new(param_ty), Box::new(body_ty)))
                }
            },

            App(f, a) => {
                let f_type = self.cml(f)?;
                let a_type = self.cml(a)?;
                if let Function(param_type, return_type) = f_type {
                    if *param_type == a_type {
                        Ok(*return_type)
                    } else {
                        Err(Box::new(FunctionTypeMismatch(*param_type, a_type)))
                    }
                } else {
                    Err(Box::new(ExpectedFunctionType))
                }
            }

            Fix(f, annot, body) => {
                let (dom, cod) = annot
                    .clone()
                    .ok_or_else(|| Box::new(MissingTypeAnnotation))?;
                self.gamma_push();
                self.gamma_insert(
                    f.clone(),
                    Function(Box::new(dom.clone()), Box::new(cod.clone())),
                );
                let body_type = self.cml(body)?;
                self.gamma_pop();
                if body_type != cod {
                    return Err(Box::new(TypeMismatch(body_type, cod.clone())));
                }
                Ok(Type::Function(Box::new(dom), Box::new(cod)))
            }

            If(cond, t, f) => {
                let cond_type = self.cml(cond)?;
                if cond_type != Bool {
                    return Err(Box::new(ExpectedBoolean));
                }
                let t_type = self.cml(t)?;
                let f_type = self.cml(f)?;
                if t_type != f_type {
                    return Err(Box::new(BranchTypeMismatch(t_type, f_type)));
                }
                Ok(t_type)
            }

            Add(l, r) => {
                let lt = self.cml(l)?;
                let rt = self.cml(r)?;
                if lt == Int && rt == Int {
                    Ok(Int)
                } else {
                    Err(Box::new(ExpectedInteger))
                }
            }

            Equal(l, r) => {
                let lt = self.cml(l)?;
                let rt = self.cml(r)?;
                if lt == Int && rt == Int {
                    Ok(Bool)
                } else {
                    Err(Box::new(ExpectedInteger))
                }
            }

            Ref(expr) => {
                let expr_type = self.cml(expr)?;
                Ok(RefType(Box::new(expr_type)))
            }

            Get(expr) => match self.cml(expr)? {
                RefType(inner_type) => Ok(*inner_type),
                _ => Err(Box::new(ExpectedReferenceType)),
            },

            Set(ref_expr, val_expr) => match self.cml(ref_expr)? {
                RefType(inner) => {
                    let val_type = self.cml(val_expr)?;
                    if val_type != *inner {
                        return Err(Box::new(TypeMismatch(val_type, *inner)));
                    }
                    Ok(Unit)
                }
                _ => Err(Box::new(ExpectedReferenceType)),
            },

            Annot(expr, ty) => {
                let expr_type = self.cml(expr)?;
                if &expr_type != ty {
                    return Err(Box::new(TypeMismatch(expr_type, ty.clone())));
                }
                Ok(ty.clone())
            }

            Bottom => Ok(Unit),
        }
    }

    pub fn session(&mut self, term: &SessionTerm) -> Result<Type, Box<dyn Error>> {
        use SessionTerm::*;
        use Type::*;
        match term {
            NewChannel(name, Some(s), body) => {
                self.gamma_push();
                self.gamma_insert(
                    name.clone(),
                    Channel(Box::new(Session(Box::new(s.clone())))),
                );
                let _ = self.session(body)?;
                self.gamma_pop();
                Ok(Unit)
            }

            NewChannel(name, None, _) => Err(Box::new(MissingAnnotationForChannel(name.clone()))),

            Send(channel, value, cont) => {
                let chan_ty = self.cml(channel)?;
                let val_ty = self.cml(value)?;
                // Stable matching: no `box` pattern
                if let Channel(inner) = &chan_ty
                    && let Session(sa) = inner.as_ref()
                    && let SessionAction::SendAction(expected, _cont_s) = &**sa
                {
                    if &val_ty != expected {
                        return Err(Box::new(TypeMismatch(val_ty, expected.clone())));
                    }
                    // (Optional) if channel is a plain variable, you could
                    // shadow it in a new scope with the continuation S.
                    // We keep it simple here:
                    let _ = self.session(cont)?;
                    return Ok(Unit);
                }
                Err(Box::new(InvalidSendOperation))
            }

            Receive(channel, var, cont) => {
                let channel_type = self.cml(channel)?;
                if let Channel(inner) = &channel_type
                    && let Session(sa) = inner.as_ref()
                    && let SessionAction::ReceiveAction(expected, _cont_s) = &**sa
                {
                    self.gamma_push();
                    self.gamma_insert(var.clone(), expected.clone());
                    let _ = self.session(cont)?;
                    self.gamma_pop();
                    return Ok(Unit);
                }

                Err(Box::new(ExpectedSessionChannel))
            }

            Select(channel, label, cont) => {
                let channel_type = self.cml(channel)?;
                let lbl = match label {
                    CmlTerm::Val(Value::Label(s)) => s.clone(),
                    _ => return Err(Box::new(ExpectedSessionChoice)),
                };
                if let Channel(inner) = &channel_type
                    && let Session(sa) = inner.as_ref()
                    && let SessionAction::SelectAction(arms) = &**sa
                {
                    if let Some((_, _)) = arms.iter().find(|(l, _)| l == &lbl) {
                        let _ = self.session(cont)?;
                        return Ok(Unit);
                    } else {
                        return Err(Box::new(InvalidBranchSelection(
                            SessionAction::SelectAction(arms.clone()),
                            SessionAction::Var(lbl),
                        )));
                    }
                }

                Err(Box::new(ExpectedSessionChannel))
            }

            Offer(channel, branches) => {
                let channel_type = self.cml(channel)?;
                let expected: Vec<(String, SessionAction)> = if let Channel(inner) = &channel_type {
                    if let Session(sa) = inner.as_ref() {
                        if let SessionAction::BranchAction(arms) = &**sa {
                            arms.clone()
                        } else {
                            return Err(Box::new(ExpectedBranch));
                        }
                    } else {
                        return Err(Box::new(ExpectedSessionChannel));
                    }
                } else {
                    return Err(Box::new(ExpectedSessionChannel));
                };
                if branches.is_empty() {
                    return Err(Box::new(EmptyBranchSet));
                }
                if branches.len() != expected.len() {
                    return Err(Box::new(BranchCountMismatch(
                        branches.len(),
                        expected.len(),
                    )));
                }

                let exp_map: HashMap<_, _> = expected.into_iter().collect();
                let mut ret_tys = Vec::with_capacity(branches.len());
                for (lbl_term, body) in branches {
                    let lbl = match lbl_term {
                        CmlTerm::Val(Value::Label(s)) => s.clone(),
                        _ => return Err(Box::new(ExpectedSessionChoice)),
                    };

                    let _next_s = exp_map.get(&lbl).ok_or_else(|| {
                        Box::new(ValueNotInBranch(lbl_term.clone())) as Box<dyn Error>
                    })?;

                    let ty = self.session(body)?;
                    ret_tys.push(ty);
                }

                let t0 = ret_tys[0].clone();
                if ret_tys.iter().any(|t| *t != t0) {
                    return Err(Box::new(BranchTypeMismatch(t0, ret_tys[1].clone())));
                }
                Ok(t0)
            }

            Parallel(p1, p2) => {
                let _ = self.session(p1)?;
                let _ = self.session(p2)?;
                Ok(Unit)
            }

            Replicate(p) => {
                let _ = self.session(p)?;
                Ok(Unit)
            }

            SVar(name) => self
                .sigma_lookup(name)
                .ok_or_else(|| Box::new(UndefinedSessionVar(name.clone())) as _),

            SessionTerm::Rec(var, body) => {
                self.sigma_insert(var);
                let _ = self.session(body)?;
                Ok(Unit)
            }

            Link(c1, c2, cont) => {
                let t1 = self.cml(c1)?;
                let t2 = self.cml(c2)?;
                let (s1, s2) = match (&t1, &t2) {
                    (Channel(a1), Channel(a2)) => match (a1.as_ref(), a2.as_ref()) {
                        (Session(s1), Session(s2)) => (s1.clone(), s2.clone()),
                        _ => return Err(Box::new(ExpectedChannelType)),
                    },
                    _ => return Err(Box::new(ExpectedChannelType)),
                };
                if !s1.is_dual_of(&s2) {
                    return Err(Box::new(ChannelTypeMismatch(t1, t2)));
                }
                let _ = self.session(cont)?;
                Ok(Unit)
            }

            End => Ok(Unit),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Runtime {
    pub arena: SharedArena,
}

impl Runtime {
    pub fn new() -> Self {
        Runtime {
            arena: Arc::new(Mutex::new(Arena::new())),
        }
    }

    pub fn run(&mut self, term: SessionTerm) -> Result<(), Box<dyn Error + Sync + Send>> {
        let mut process = Process::new(term);
        let _ = eval_game(&mut process, &self.arena)?;
        Ok(())
    }

    pub fn arena_dot(&self) -> String {
        let ar = self.arena.lock().unwrap();
        ar.to_dot()
    }
}
