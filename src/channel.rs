use crate::{
    error::{
        MemoryError::*,
        SessionError::{self, *},
        SyntaxError::*,
    },
    game_semantics::Process,
    syntax::{CmlTerm, SessionTerm, Type, Value},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    error::Error,
    fmt::{Display, Formatter},
    sync::{Arc, Mutex, Weak},
};

#[derive(Debug, Clone, Default)]
pub struct ChannelInternal {
    pub name: String,
    pub queue: VecDeque<Value>,
    pub machine: ProtocolMachine,
    pub linked_to: Option<Weak<Mutex<ChannelInternal>>>,
    pub composed: bool,
    pub restricted: bool,
    pub creation_node: Option<usize>,
    pub last_send_node: Option<usize>,
    pub last_receive_node: Option<usize>,
}

impl PartialEq for ChannelInternal {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.queue == other.queue
            && self.machine == other.machine
            && self.composed == other.composed
    }
}

impl ChannelInternal {
    pub fn new(name: &str) -> Self {
        ChannelInternal {
            name: name.to_string(),
            queue: VecDeque::new(),
            machine: ProtocolMachine::default(),
            linked_to: None,
            composed: false,
            restricted: false,
            creation_node: None,
            last_send_node: None,
            last_receive_node: None,
        }
    }

    pub fn with_protocol(name: &str, action: SessionAction) -> Self {
        ChannelInternal {
            name: name.to_string(),
            queue: VecDeque::new(),
            machine: ProtocolMachine::new(action),
            linked_to: None,
            composed: false,
            restricted: false,
            creation_node: None,
            last_send_node: None,
            last_receive_node: None,
        }
    }

    pub fn restricted(name: &str, creation_node: usize) -> Self {
        ChannelInternal {
            name: name.to_string(),
            queue: VecDeque::new(),
            machine: ProtocolMachine::default(),
            linked_to: None,
            composed: false,
            restricted: true,
            creation_node: Some(creation_node),
            last_send_node: None,
            last_receive_node: None,
        }
    }

    pub fn restricted_with_action(name: &str, action: SessionAction, creation_node: usize) -> Self {
        ChannelInternal {
            name: name.to_string(),
            queue: VecDeque::new(),
            machine: ProtocolMachine::new(action),
            linked_to: None,
            composed: false,
            restricted: true,
            creation_node: Some(creation_node),
            last_send_node: None,
            last_receive_node: None,
        }
    }

    pub fn send(chan: &Arc<Mutex<ChannelInternal>>, value: Value) -> Result<(), Box<dyn Error + Send + Sync>> {
        let mut c = chan.lock().unwrap();
        let expected_type = c.machine.current.expected_type()?;

        match &c.machine.current {
            SessionAction::SendAction(t, _) if *t == expected_type => {}
            SessionAction::SendAction(t, _) => {
                return Err(Box::new(TypeMismatch(expected_type, t.clone())));
            }
            other => {
                return Err(Box::new(InvalidTransition(
                    other.clone(),
                    SessionAction::End,
                )));
            }
        }

        let peer_action = c.machine.current.dual();

        if c.composed {
            let peer_arc = c
                .linked_to
                .as_ref()
                .and_then(|w| w.upgrade())
                .ok_or_else(|| Box::new(DisconnectedChannel(c.name.clone())))?;

            drop(c);

            let (first, second) = if Arc::as_ptr(chan) <= Arc::as_ptr(&peer_arc) {
                (chan.clone(), peer_arc.clone())
            } else {
                (peer_arc.clone(), chan.clone())
            };

            let mut c1 = first.lock().unwrap();
            let mut c2 = second.lock().unwrap();

            let (c_guard, peer_guard) = if Arc::as_ptr(chan) <= Arc::as_ptr(&peer_arc) {
                (&mut c1, &mut c2)
            } else {
                (&mut c2, &mut c1)
            };

            c_guard
                .machine
                .linked_transition(peer_action.clone(), &mut peer_guard.machine)?;

            peer_guard.queue.push_back(value);
            return Ok(());
        }

        c.machine.transition(peer_action)?;
        c.queue.push_back(value);
        Ok(())
    }

    pub fn receive(chan: &Arc<Mutex<ChannelInternal>>) -> Result<Value, Box<dyn Error + Send + Sync>> {
        let mut c = chan.lock().unwrap();

        let _expected_type = match &c.machine.current {
            SessionAction::ReceiveAction(t, _) => t.clone(),
            other => {
                return Err(Box::new(InvalidTransition(
                    other.clone(),
                    SessionAction::End,
                )));
            }
        };

        let peer_action = c.machine.current.dual();

        if c.composed {
            let peer_arc = c
                .linked_to
                .as_ref()
                .and_then(|w| w.upgrade())
                .ok_or_else(|| Box::new(DisconnectedChannel(c.name.clone())))?;

            drop(c);

            let (first, second) = if Arc::as_ptr(chan) <= Arc::as_ptr(&peer_arc) {
                (chan.clone(), peer_arc.clone())
            } else {
                (peer_arc.clone(), chan.clone())
            };

            let mut c1 = first.lock().unwrap();
            let mut c2 = second.lock().unwrap();

            let (c_guard, peer_guard) = if Arc::as_ptr(chan) <= Arc::as_ptr(&peer_arc) {
                (&mut c1, &mut c2)
            } else {
                (&mut c2, &mut c1)
            };

            c_guard
                .machine
                .linked_transition(peer_action.clone(), &mut peer_guard.machine)?;

            let value = c_guard
                .queue
                .pop_front()
                .ok_or_else(|| Box::new(EmptyChannel(c_guard.name.clone())))?;

            return Ok(value);
        }

        c.machine.transition(peer_action)?;
        let value = c
            .queue
            .pop_front()
            .ok_or_else(|| Box::new(EmptyChannel(c.name.clone())))?;
        Ok(value)
    }

    pub fn handle_select(
        channel: &Arc<Mutex<ChannelInternal>>,
        label: Value,
        continuation: SessionTerm,
        process: &mut Process,
    ) -> Result<(), Box<dyn Error + Send + Sync>> {
        let lbl = match label {
            Value::Label(s) => s,
            _ => return Err(Box::new(ExpectedSessionChoice)),
        };

        let peer_opt = {
            let mut c = channel.lock().unwrap();
            let arms = match &c.machine.current {
                SessionAction::SelectAction(arms) => arms,
                _ => return Err(Box::new(ExpectedSessionChannel)),
            };

            if !arms.iter().any(|(l, _)| l == &lbl) {
                return Err(Box::new(InvalidBranchSelection(
                    SessionAction::SelectAction(arms.clone()),
                    SessionAction::Var(lbl.clone()),
                )));
            }

            c.machine.choose_label(&lbl)?;
            c.linked_to.as_ref().and_then(|w| w.upgrade())
        };

        if let Some(peer) = peer_opt {
            peer.lock().unwrap().queue.push_back(Value::Label(lbl.clone()));
        } else {
            channel.lock().unwrap().queue.push_back(Value::Label(lbl.clone()));
        }

        process.term = continuation;
        Ok(())
    }

    pub fn handle_offer(
        channel: &Arc<Mutex<ChannelInternal>>,
        branches: Vec<(Value, SessionTerm)>,
        process: &mut Process,
    ) -> Result<Value, Box<dyn Error + Send + Sync>> {
        let (lbl, _peer_opt) = {
            let mut c = channel.lock().unwrap();

            let label = c
                .queue
                .pop_front()
                .ok_or_else(|| EmptyChannel(c.name.clone()))?;
            let lbl = match &label {
                Value::Label(s) => s.clone(),
                _ => return Err(Box::new(ExpectedSessionChoice)),
            };

            match &c.machine.current {
                SessionAction::BranchAction(arms) => {
                    if !arms.iter().any(|(l, _)| l == &lbl) {
                        return Err(Box::new(InvalidBranchSelection(
                            SessionAction::BranchAction(arms.clone()),
                            SessionAction::Var(lbl.clone()),
                        )));
                    }
                }
                _ => return Err(Box::new(ExpectedSessionChannel)),
            }
            c.machine.accept_label(&lbl)?;
            (lbl, c.linked_to.as_ref().and_then(|w| w.upgrade()))
        };

        let idx = branches.iter().position(|(v, _)| matches!(v, Value::Label(l) if l == &lbl))
            .ok_or_else(|| Box::new(ValueNotInBranch(CmlTerm::Val(Value::Label(lbl.clone())))))?;
        let (_, cont) = branches.into_iter().nth(idx).unwrap();

        process.term = cont;
        Ok(Value::Label(lbl))
    }

    pub fn mark_composed(&mut self, other: &Weak<Mutex<ChannelInternal>>) {
        self.composed = true;
        self.linked_to = Some(other.clone());
    }

    pub fn link_channels(
        chan1: &Arc<Mutex<ChannelInternal>>,
        chan2: &Arc<Mutex<ChannelInternal>>,
    ) -> Result<(), Box<dyn Error + Send + Sync>> {
        let (a, b) = if Arc::as_ptr(chan1) <= Arc::as_ptr(chan2) {
            (chan1, chan2)
        } else {
            (chan2, chan1)
        };

        let mut c1 = a.lock().unwrap();
        let mut c2 = b.lock().unwrap();

        ProtocolMachine::validate_composition(&c1.machine, &c2.machine)?;

        let w1 = Arc::downgrade(chan1);
        let w2 = Arc::downgrade(chan2);

        c1.mark_composed(&w2);
        c2.mark_composed(&w1);

        Ok(())
    }

    pub fn validate_final_state(&self) -> Result<(), Box<dyn Error>> {
        if !self.queue.is_empty() {
            return Err(Box::new(ChannelPending(self.name.clone())));
        }

        if let SessionAction::End = self.machine.current {
            Ok(())
        } else {
            Err(Box::new(IncompleteSession(
                self.name.clone(),
                self.machine.current.clone(),
            )))
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProtocolMachine {
    pub current: SessionAction,
    pub stack: Vec<SessionAction>,
    pub history: Vec<SessionAction>,
}

impl ProtocolMachine {
    pub fn new(initial: SessionAction) -> Self {
        ProtocolMachine {
            current: initial,
            stack: Vec::new(),
            history: Vec::new(),
        }
    }

    pub fn choose_label(&mut self, lbl: &str) -> Result<(), Box<dyn Error + Send + Sync>> {
        match &self.current {
            SessionAction::SelectAction(arms) => {
                if let Some((_, next)) = arms.iter().find(|(l, _)| l == lbl) {
                    self.history.push(self.current.clone());
                    self.current = next.clone();
                    Ok(())
                } else {
                    Err(Box::new(InvalidBranchLabel(lbl.to_string())))
                }
            }
            _ => Err(Box::new(ExpectedSelect)),
        }
    }

    pub fn accept_label(&mut self, lbl: &str) -> Result<(), Box<dyn Error + Send + Sync>> {
        match &self.current {
            SessionAction::BranchAction(arms) => {
                if let Some((_, next)) = arms.iter().find(|(l, _)| l == lbl) {
                    self.history.push(self.current.clone());
                    self.current = next.clone();
                    Ok(())
                } else {
                    Err(Box::new(InvalidBranchLabel(lbl.to_string())))
                }
            }
            _ => Err(Box::new(ExpectedOffer)),
        }
    }

    pub fn validate_transition(&self, action: SessionAction) -> Result<(), Box<dyn Error + Send + Sync>> {
        if !self.current.is_dual_of(&action) {
            return Err(Box::new(InvalidTransition(self.current.clone(), action)));
        }
        Ok(())
    }

    fn process_state(&mut self, peer_action: SessionAction) -> SessionAction {
        use SessionAction::*;
        let new_state = match (&self.current, &peer_action) {
            (SendAction(_, cont), ReceiveAction(_, _)) => (**cont).clone(),
            (ReceiveAction(_, cont), SendAction(_, _)) => (**cont).clone(),
            (RecAction(_, body), _) => (**body).clone(),
            _ => self.current.clone(),
        };
        self.history.push(self.current.clone());
        self.current = new_state.clone();
        new_state
    }

    pub fn transition(&mut self, peer_action: SessionAction) -> Result<(), Box<dyn Error + Send + Sync>> {
        self.validate_transition(peer_action.clone())?;
        let _ = self.process_state(peer_action);
        Ok(())
    }

    pub fn linked_transition(
        &mut self,
        peer_action: SessionAction,
        linked_machine: &mut ProtocolMachine,
    ) -> Result<(), Box<dyn Error + Send + Sync>> {
        self.validate_transition(peer_action.clone())?;
        linked_machine.validate_transition(peer_action.dual())?;

        let _ = self.process_state(peer_action.clone());
        let _ = linked_machine.process_state(peer_action.dual());

        Ok(())
    }

    pub fn validate_continuation(&self, cont: &SessionTerm) -> Result<(), Box<dyn Error + Send + Sync>> {
        use SessionAction::*;
        match (&self.current, cont) {
            (SendAction(_, _), SessionTerm::Send(_, _, _)) => Ok(()),
            (ReceiveAction(_, _), SessionTerm::Receive(_, _, _)) => Ok(()),
            (SelectAction(_), SessionTerm::Select(_, _, _)) => Ok(()),
            (BranchAction(_), SessionTerm::Offer(_, _)) => Ok(()),
            _ => Err(Box::new(InvalidContinuation)),
        }
    }

    pub fn validate_composition(
        machine1: &ProtocolMachine,
        machine2: &ProtocolMachine,
    ) -> Result<(), SessionError> {
        machine1
            .current
            .validate_duality_all_paths(&machine2.current)
    }

    pub fn step_with_peer_action(
        &mut self,
        peer_action: SessionAction,
    ) -> Result<SessionAction, Box<dyn Error + Send + Sync>> {
        self.validate_transition(peer_action.clone())?;
        Ok(self.process_state(peer_action))
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum SessionAction {
    Var(String),
    SendAction(Type, Box<SessionAction>),
    ReceiveAction(Type, Box<SessionAction>),
    SelectAction(Vec<(String, SessionAction)>),
    BranchAction(Vec<(String, SessionAction)>),
    RecAction(String, Box<SessionAction>),
    #[default]
    End,
}

impl Display for SessionAction {
    fn fmt(&self, fmt: &mut Formatter<'_>) -> std::fmt::Result {
        use SessionAction::*;
        match self {
            Var(name) => write!(fmt, "{name}"),
            SendAction(t, c) => write!(fmt, "!>{t}. {c}"),
            ReceiveAction(t, c) => write!(fmt, "?<{t}. {c}"),
            SelectAction(actions) => {
                let actions_str: Vec<String> = actions
                    .iter()
                    .map(|(l, s)| format!("{}: {}", l, s))
                    .collect();
                write!(fmt, "⊕{{{}}}", actions_str.join(", "))
            }
            BranchAction(actions) => {
                let actions_str: Vec<String> = actions
                    .iter()
                    .map(|(l, s)| format!("{}: {}", l, s))
                    .collect();
                write!(fmt, "&{{{}}}", actions_str.join(", "))
            }
            RecAction(name, body) => write!(fmt, "μ {name}. {body}"),
            End => write!(fmt, "end"),
        }
    }
}

impl SessionAction {
    pub fn dual(&self) -> Self {
        use SessionAction::*;
        match self {
            Var(name) => Var(name.clone()),
            SendAction(t, c) => ReceiveAction(t.clone(), Box::new(c.dual())),
            ReceiveAction(t, c) => SendAction(t.clone(), Box::new(c.dual())),
            SelectAction(actions) => {
                BranchAction(actions.iter().map(|(l, s)| (l.clone(), s.dual())).collect())
            }
            BranchAction(actions) => {
                SelectAction(actions.iter().map(|(l, s)| (l.clone(), s.dual())).collect())
            }
            RecAction(name, body) => RecAction(name.clone(), Box::new(body.dual())),
            End => End,
        }
    }

    pub fn is_dual_of(&self, other: &SessionAction) -> bool {
        use SessionAction::*;
        match (self, other) {
            (End, End) => true,

            (Var(a), Var(b)) => a == b,

            (SendAction(t1, c1), ReceiveAction(t2, c2))
            | (ReceiveAction(t1, c1), SendAction(t2, c2)) => t1 == t2 && c1.is_dual_of(c2),

            (RecAction(x1, b1), RecAction(x2, b2)) => x1 == x2 && b1.is_dual_of(b2),

            (SelectAction(a1), BranchAction(a2)) | (BranchAction(a1), SelectAction(a2)) => {
                if a1.len() != a2.len() {
                    return false;
                }
                let m1: HashMap<_, _> = a1.iter().map(|(l, s)| (l, s)).collect();
                let m2: HashMap<_, _> = a2.iter().map(|(l, s)| (l, s)).collect();
                m1.len() == m2.len()
                    && m1
                        .iter()
                        .all(|(l, s1)| m2.get(l).is_some_and(|s2| s1.is_dual_of(s2)))
            }

            _ => false,
        }
    }

    pub fn next_state(self) -> Self {
        use SessionAction::*;
        match self {
            Var(x) => Var(x),
            RecAction(_, body) => *body,
            SendAction(_, cont) | ReceiveAction(_, cont) => cont.dual(),
            SelectAction(mut xs) | BranchAction(mut xs) => {
                if let Some((_, s)) = xs.drain(..1).next() {
                    s.dual()
                } else {
                    End
                }
            }
            End => End,
        }
    }

    pub fn unfold_recursive(&mut self, name: &str, replacement: &SessionAction) {
        use SessionAction::*;
        match self {
            Var(n) if n == name => *self = replacement.clone(),
            RecAction(n, body) if n == name => body.unfold_recursive(name, replacement),

            SendAction(_, cont) | ReceiveAction(_, cont) => {
                cont.unfold_recursive(name, replacement)
            }

            SelectAction(v) | BranchAction(v) => {
                for (_, s) in v.iter_mut() {
                    s.unfold_recursive(name, replacement);
                }
            }

            _ => {}
        }
    }

    pub fn can_unfold(&self, name: &str) -> bool {
        use SessionAction::*;
        match self {
            RecAction(n, _) if n == name => true,
            SendAction(_, c) | ReceiveAction(_, c) => c.can_unfold(name),
            SelectAction(v) | BranchAction(v) => v.iter().any(|(_, s)| s.can_unfold(name)),
            _ => false,
        }
    }

    pub fn allows_select(&self) -> bool {
        use SessionAction::*;
        match self {
            SelectAction(_) => true,
            SendAction(_, c) | ReceiveAction(_, c) | RecAction(_, c) => c.allows_select(),
            BranchAction(v) => v.iter().any(|(_, s)| s.allows_select()),
            _ => false,
        }
    }

    pub fn allows_offer(&self) -> bool {
        use SessionAction::*;
        match self {
            BranchAction(_) => true,
            SendAction(_, c) | ReceiveAction(_, c) | RecAction(_, c) => c.allows_offer(),
            SelectAction(v) => v.iter().any(|(_, s)| s.allows_offer()),
            _ => false,
        }
    }

    pub fn expected_type(&self) -> Result<Type, Box<dyn Error + Send + Sync>> {
        use SessionAction::*;
        match self {
            SendAction(t, _) | ReceiveAction(t, _) => Ok(t.clone()),
            _ => Err(Box::new(ExpectedSendOrReceive)),
        }
    }

    fn dfs_validate_duality(
        &self,
        other: &SessionAction,
        seen: &mut HashSet<(usize, usize)>,
    ) -> Result<(), SessionError> {
        use SessionAction::*;

        let key = (self as *const _ as usize, other as *const _ as usize);
        if !seen.insert(key) {
            return Ok(());
        }

        match (self, other) {
            (End, End) => Ok(()),

            (Var(_), Var(_)) => Ok(()),

            (SendAction(t1, c1), ReceiveAction(t2, c2))
            | (ReceiveAction(t1, c1), SendAction(t2, c2)) => {
                if t1 != t2 {
                    return Err(InvalidComposition(self.clone(), other.clone()));
                }
                c1.dfs_validate_duality(c2, seen)
            }

            (RecAction(x1, b1), RecAction(x2, b2)) if x1 == x2 => b1.dfs_validate_duality(b2, seen),

            (SelectAction(xs), BranchAction(ys)) | (BranchAction(xs), SelectAction(ys)) => {
                let mx: HashMap<_, _> = xs.iter().cloned().collect();
                let my: HashMap<_, _> = ys.iter().cloned().collect();

                if mx.len() != my.len() || !mx.keys().all(|k| my.contains_key(k)) {
                    return Err(BranchCountMismatch(mx.len(), my.len()));
                }

                for (lbl, sx) in mx {
                    sx.dfs_validate_duality(my.get(&lbl).unwrap(), seen)?
                }

                Ok(())
            }

            _ => Err(InvalidComposition(self.clone(), other.clone())),
        }
    }

    pub fn validate_duality_all_paths(&self, other: &SessionAction) -> Result<(), SessionError> {
        let mut seen = HashSet::new();
        self.dfs_validate_duality(other, &mut seen)
    }
}

#[cfg(test)]
pub mod test {
    use crate::channel::ProtocolMachine;
    #[test]
    fn send_receive_advances_both_sides() {
        use crate::channel::SessionAction::*;
        use crate::syntax::Type;

        let s = SendAction(Type::Int, Box::new(End));
        let r = ReceiveAction(Type::Int, Box::new(End));

        let mut m1 = ProtocolMachine::new(s.clone()); // local expects to send
        let mut m2 = ProtocolMachine::new(r.clone()); // peer expects to receive

        // Apply peer events: m1 sees peer Receive, m2 sees peer Send
        m1.transition(ReceiveAction(Type::Int, Box::new(End)))
            .unwrap();
        m2.transition(SendAction(Type::Int, Box::new(End))).unwrap();

        assert_eq!(m1.current, End);
        assert_eq!(m2.current, End);
    }

    #[test]
    fn select_offer_picks_label_continuation() {
        use crate::channel::SessionAction::*;
        let s = SelectAction(vec![
            ("L".into(), End),
            ("R".into(), RecAction("X".into(), Box::new(End))),
        ]);
        let b = s.dual();

        let mut m_sel = ProtocolMachine::new(s);
        let mut m_off = ProtocolMachine::new(b);

        m_sel.choose_label("R").unwrap();
        m_off.accept_label("R").unwrap();

        assert_eq!(m_sel.current, RecAction("X".into(), Box::new(End)));
        assert_eq!(m_off.current, RecAction("X".into(), Box::new(End)));
    }

    #[test]
    fn channel_select_offer_flow() {
        use crate::channel::{ChannelInternal, SessionAction::*};
        use std::sync::{Arc, Mutex};

        let c1 = Arc::new(Mutex::new(ChannelInternal::with_protocol(
            "c1",
            SelectAction(vec![("A".into(), End), ("B".into(), End)]),
        )));
        let c2 = Arc::new(Mutex::new(ChannelInternal::with_protocol(
            "c2",
            BranchAction(vec![("A".into(), End), ("B".into(), End)]),
        )));

        ChannelInternal::link_channels(&c1, &c2).unwrap();

        let mut p1 = crate::game_semantics::Process::new(crate::syntax::SessionTerm::End);
        let mut p2 = crate::game_semantics::Process::new(crate::syntax::SessionTerm::End);

        ChannelInternal::handle_select(
            &c1,
            crate::syntax::Value::Label("B".into()),
            crate::syntax::SessionTerm::End,
            &mut p1,
        )
        .unwrap();
        let got = ChannelInternal::handle_offer(
            &c2,
            vec![
                (
                    crate::syntax::Value::Label("A".into()),
                    crate::syntax::SessionTerm::End,
                ),
                (
                    crate::syntax::Value::Label("B".into()),
                    crate::syntax::SessionTerm::End,
                ),
            ],
            &mut p2,
        )
        .unwrap();

        assert_eq!(got, crate::syntax::Value::Label("B".into()));
        assert!(matches!(c1.lock().unwrap().machine.current, End));
        assert!(matches!(c2.lock().unwrap().machine.current, End));
    }
}
