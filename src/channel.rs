use crate::{
    error::{
        LinearError::*,
        MemoryError::*,
        SessionError::{self, *},
        SyntaxError::{self, *},
    },
    runtime::Process,
    syntax::{Term, Type, Value},
};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    error::Error,
    rc::{Rc, Weak},
};

#[derive(Debug, Clone, Default)]
pub struct ChannelInternal {
    pub name: String,
    pub queue: VecDeque<Value>,
    pub machine: ProtocolMachine,
    pub linked_to: Option<Weak<RefCell<ChannelInternal>>>,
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

    pub fn send(&mut self, value: Value) -> Result<(), Box<dyn Error>> {
        let value_type = value.get_type()?;
        let action = SessionAction::Send(value_type);

        if self.composed {
            if let Some(linked) = &self.linked_to {
                if let Some(linked) = linked.upgrade() {
                    self.machine
                        .linked_transition(action, &mut linked.borrow_mut().machine)?;
                    let mut linked = linked.borrow_mut();
                    linked.queue.push_back(value.clone());
                    return Ok(());
                }
            } else {
                return Err(Box::new(CouldntFindPartner(self.name.clone())));
            }
        }

        self.machine.transition(action)?;
        self.queue.push_back(value);
        Ok(())
    }

    pub fn receive(&mut self) -> Result<Value, Box<dyn Error>> {
        use SessionAction::*;

        let expected_type = self.machine.current.expected_type()?;
        self.machine.transition(Receive(expected_type.clone()))?;
        let value = self
            .queue
            .pop_front()
            .ok_or(EmptyChannel(self.name.clone()))?;
        Ok(value)
    }

    pub fn mark_composed(&mut self, other: &Weak<RefCell<ChannelInternal>>) {
        self.composed = true;
        self.linked_to = Some(other.clone());
    }

    pub fn handle_select(
        channel: &RefCell<ChannelInternal>,
        label: Value,
        continuation: Term,
        process: &mut Process,
    ) -> Result<(), Box<dyn Error>> {
        let protocol_state = channel.borrow().machine.current.clone();
        let mut chan = channel.borrow_mut();

        let session_type = if let Some(session_type) = label.get_session_type() {
            session_type
        } else {
            return Err(Box::new(ExpectedSessionChoice));
        };

        if let SessionAction::Select(actions) = &protocol_state {
            if !actions.contains(&session_type) {
                return Err(Box::new(InvalidBranchSelection(
                    session_type,
                    protocol_state,
                )));
            }
        }

        chan.send(label)?;
        process.term = continuation;
        Ok(())
    }

    pub fn handle_offer(
        channel: &RefCell<ChannelInternal>,
        branches: Vec<(Value, Box<Term>)>,
        process: &mut Process,
    ) -> Result<Value, Box<dyn Error>> {
        let mut chan = channel.borrow_mut();
        let choice = chan.receive()?;

        for (label, body) in branches {
            if label == choice {
                process.term = *body;
                return Ok(choice);
            }
        }

        Err(Box::new(ValueNotInBranch(choice)))
    }

    pub fn link_channels(
        chan1: &Rc<RefCell<ChannelInternal>>,
        chan2: &Rc<RefCell<ChannelInternal>>,
    ) -> Result<(), Box<dyn Error>> {
        let mut c1 = chan1.borrow_mut();
        let mut c2 = chan2.borrow_mut();

        ProtocolMachine::validate_composition(&c1.machine, &c2.machine)?;

        let weak_c1 = Rc::downgrade(chan1);
        let weak_c2 = Rc::downgrade(chan2);

        c1.mark_composed(&weak_c2);
        c2.mark_composed(&weak_c1);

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

    pub fn validate_transition(&self, action: SessionAction) -> Result<(), Box<dyn Error>> {
        if !self.current.is_dual_of(&action) {
            return Err(Box::new(InvalidTransition(self.current.clone(), action)));
        }
        Ok(())
    }

    fn process_state(
        &mut self,
        action: SessionAction,
        linked_machine: Option<&mut ProtocolMachine>,
    ) -> Result<SessionAction, Box<dyn Error>> {
        use SessionAction::*;
        let new_state = action.next_state();
        let mut dual_state = new_state.dual();

        match new_state.clone() {
            Loop(mut body) => {
                *body = body.next_state();
            }

            Split(a, b) => {
                self.stack.push(*a.clone());
                self.stack.push(*b.clone());
            }

            Rec(name, _) => {
                if let Some(partner) = linked_machine {
                    dual_state.unfold_recursive(&name, &partner.current);
                }
            }

            Merge(a, b) => {
                if let Some(partner) = linked_machine {
                    partner.stack.push(a.dual());
                    partner.stack.push(b.dual());
                }
            }
            _ => {}
        }
        self.history.push(self.current.clone());
        self.current = new_state.clone();
        Ok(new_state)
    }

    pub fn transition(&mut self, action: SessionAction) -> Result<(), Box<dyn Error>> {
        self.validate_transition(action.clone())?;
        self.process_state(action.clone(), None)?;
        Ok(())
    }

    pub fn linked_transition(
        &mut self,
        action: SessionAction,
        linked_machine: &mut ProtocolMachine,
    ) -> Result<(), Box<dyn Error>> {
        self.validate_transition(action.clone())?;
        linked_machine.validate_transition(action.dual())?;
        self.process_state(action.clone(), Some(linked_machine))?;
        Ok(())
    }

    pub fn validate_continuation(&self, cont: &Term) -> Result<(), Box<dyn Error>> {
        match (&self.current, cont) {
            (SessionAction::Send(_), Term::Send(_, _)) => Ok(()),
            (SessionAction::Receive(_), Term::Receive(_, _, _)) => Ok(()),
            _ => Err(Box::new(InvalidContinuation)),
        }
    }

    pub fn validate_composition(
        machine1: &ProtocolMachine,
        machine2: &ProtocolMachine,
    ) -> Result<(), SessionError> {
        if machine1.stack.len() != machine2.stack.len() {
            return Err(StackMismatch(machine1.stack.len(), machine2.stack.len()));
        }

        let mut stack = vec![(machine1.current.clone(), machine2.current.clone())];

        while let Some((a, b)) = stack.pop() {
            if !a.is_dual_of(&b) {
                return Err(DualityMismatch(a, b));
            }

            match (a.clone().next_state(), b.clone().next_state()) {
                (SessionAction::Split(a1, a2), SessionAction::Merge(b1, b2)) => {
                    stack.push((*a1, *b1));
                    stack.push((*a2, *b2));
                }
                (SessionAction::End, SessionAction::End) => break,
                _ => return Err(InvalidComposition(a, b)),
            }
        }

        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum SessionAction {
    Var(String),
    Send(Type),
    Receive(Type),
    Select(Vec<SessionAction>),
    Branch(Vec<SessionAction>),
    Loop(Box<SessionAction>),
    Rec(String, Box<SessionAction>),
    Split(Box<SessionAction>, Box<SessionAction>),
    Merge(Box<SessionAction>, Box<SessionAction>),
    #[default]
    End,
}

impl SessionAction {
    pub fn dual(&self) -> Self {
        use SessionAction::*;
        match self {
            Var(name) => Var(name.clone()),
            Send(t) => Receive(t.clone()),
            Receive(t) => Send(t.clone()),
            Select(actions) => Branch(actions.iter().map(|a| a.dual()).collect()),
            Branch(actions) => Select(actions.iter().map(|a| a.dual()).collect()),
            Loop(action) => Loop(Box::new(action.dual())),
            Rec(name, body) => Rec(name.clone(), Box::new(body.dual())),
            Split(a1, a2) => Merge(Box::new(a1.dual()), Box::new(a2.dual())),
            Merge(a1, a2) => Split(Box::new(a1.dual()), Box::new(a2.dual())),
            End => End,
        }
    }

    pub fn is_dual_of(&self, other: &SessionAction) -> bool {
        use SessionAction::*;
        match (self, other) {
            (Var(n1), Var(n2)) => n1 == n2,
            (Send(t1), Receive(t2)) => t1 == t2,
            (Receive(t1), Send(t2)) => t1 == t2,
            (Select(a1), Branch(a2)) => a1.iter().zip(a2).all(|(a, b)| a.is_dual_of(b)),
            (Branch(a1), Select(a2)) => a1.iter().zip(a2).all(|(a, b)| a.is_dual_of(b)),
            (Loop(a1), Loop(a2)) => a1.is_dual_of(a2),
            (Rec(name1, b1), Rec(name2, b2)) => name1 == name2 && b1.is_dual_of(b2),
            (Split(a1, a2), Merge(b1, b2)) => a1.is_dual_of(b1) && a2.is_dual_of(b2),
            (Merge(a1, a2), Split(b1, b2)) => a1.is_dual_of(b1) && a2.is_dual_of(b2),
            (End, End) => true,
            _ => false,
        }
    }

    pub fn check_linearity(&self) -> Result<(), Box<dyn Error>> {
        let mut count = HashMap::new();
        self.count_uses(&mut count)?;
        Ok(count
            .into_iter()
            .find(|(_, uses)| *uses != 1)
            .map(|(var, _)| Err(Box::new(IncorrectSessionVariableUses(var))))
            .unwrap_or(Ok(()))?)
    }

    pub fn count_uses(&self, count: &mut HashMap<String, usize>) -> Result<usize, SyntaxError> {
        use SessionAction::*;
        match self {
            Var(name) => {
                *count.entry(name.clone()).or_insert(0) += 1;
                Ok(1)
            }
            Rec(name, _) => {
                *count.entry(name.clone()).or_insert(0) += 1;
                Ok(1)
            }

            Select(actions) | Branch(actions) => {
                let mut total = 0;
                for action in actions {
                    total += action.count_uses(count)?;
                }
                Ok(total)
            }

            Loop(body) => body.count_uses(count),

            Split(a, b) | Merge(a, b) => {
                let mut total = 0;
                total += a.count_uses(count)?;
                total += b.count_uses(count)?;
                Ok(total)
            }
            Send(_) | Receive(_) | End => Ok(0),
        }
    }

    pub fn next_state(self) -> Self {
        use SessionAction::*;
        match self {
            Var(name) => Var(name),
            Select(actions) => actions[0].clone(),
            Branch(actions) => actions[0].dual(),
            Loop(body) => *body,
            Rec(name, body) => {
                let mut new_body = (*body).clone();
                new_body.unfold_recursive(
                    &name,
                    &SessionAction::Rec(name.clone(), Box::new(new_body.clone())),
                );
                new_body.next_state()
            }
            Split(a, _) => *a,
            Merge(_, b) => b.dual(),
            _ => End,
        }
    }

    pub fn unfold_recursive(&mut self, name: &str, replacement: &SessionAction) {
        use SessionAction::*;
        match self {
            Var(n) if n == name => {
                *self = replacement.clone();
            }
            Rec(n, body) if n == name => {
                body.unfold_recursive(name, replacement);
            }
            Select(actions) | Branch(actions) => actions
                .iter_mut()
                .for_each(|a| a.unfold_recursive(name, replacement)),

            Loop(body) => body.unfold_recursive(name, replacement),
            Split(a, b) | Merge(a, b) => {
                a.unfold_recursive(name, replacement);
                b.unfold_recursive(name, replacement);
            }
            _ => {}
        }
    }

    pub fn can_unfold(&self, name: &str) -> bool {
        use SessionAction::*;
        match self {
            Rec(n, _) if n == name => true,
            Select(actions) | Branch(actions) => actions.iter().any(|a| a.can_unfold(name)),
            Loop(body) => body.can_unfold(name),
            Split(a, b) => a.can_unfold(name) || b.can_unfold(name),
            Merge(a, b) => a.can_unfold(name) || b.can_unfold(name),
            _ => false,
        }
    }

    pub fn allows_select(&self) -> bool {
        use SessionAction::*;
        match self {
            Select(_) => true,
            Branch(actions) => actions.iter().any(SessionAction::allows_select),
            Loop(body) => body.allows_select(),
            Rec(_, body) => body.allows_select(),
            _ => false,
        }
    }

    pub fn allows_offer(&self) -> bool {
        use SessionAction::*;
        match self {
            Branch(_) => true,
            Select(actions) => actions.iter().any(SessionAction::allows_offer),
            Loop(body) => body.allows_offer(),
            Rec(_, body) => body.allows_offer(),
            _ => false,
        }
    }

    pub fn expected_type(&self) -> Result<Type, Box<dyn Error>> {
        use SessionAction::*;
        match self {
            Send(t) => Ok(t.clone()),
            Receive(t) => Ok(t.clone()),
            _ => Err(Box::new(ExpectedSendOrReceive)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    fn setup_channel(name: &str) -> Rc<RefCell<ChannelInternal>> {
        Rc::new(RefCell::new(ChannelInternal::new(name)))
    }

    fn setup_channel_with_protocol(
        name: &str,
        initial_action: SessionAction,
    ) -> Rc<RefCell<ChannelInternal>> {
        Rc::new(RefCell::new(ChannelInternal::with_protocol(
            name,
            initial_action,
        )))
    }

    #[test]
    fn test_new_channel_initialization() {
        let channel = setup_channel("test_channel");
        let channel_ref = channel.borrow();

        assert_eq!(channel_ref.name, "test_channel");
        assert!(channel_ref.queue.is_empty());
        assert_eq!(channel_ref.machine.current, SessionAction::End);
        assert!(!channel_ref.composed);
        assert!(channel_ref.linked_to.is_none());
    }

    #[test]
    fn test_basic_send_receive() {
        let chan = setup_channel_with_protocol("test_channel", SessionAction::Receive(Type::Int));
        let value = Value::Int(42);

        chan.borrow_mut().send(value.clone()).unwrap();
        assert_eq!(chan.borrow().queue.len(), 1);
        assert_eq!(chan.borrow().machine.current, SessionAction::End);

        let chan = setup_channel_with_protocol("test_channel", SessionAction::Send(Type::Int));
        chan.borrow_mut().queue.push_back(value.clone());
        let received = chan.borrow_mut().receive().unwrap();
        assert_eq!(received, value);
        assert!(chan.borrow().queue.is_empty());
        assert_eq!(chan.borrow().machine.current, SessionAction::End);
    }

    #[test]
    fn test_linking_channels() {
        let chan1 = setup_channel("channel1");
        let chan2 = setup_channel("channel2");

        ChannelInternal::link_channels(&chan1, &chan2).unwrap();

        let c1 = chan1.borrow();
        let c2 = chan2.borrow();
        assert!(c1.composed);
        assert!(c2.composed);
        assert!(Rc::ptr_eq(
            &c1.linked_to.as_ref().unwrap().upgrade().unwrap(),
            &chan2
        ));
        assert!(Rc::ptr_eq(
            &c2.linked_to.as_ref().unwrap().upgrade().unwrap(),
            &chan1
        ));
    }

    #[test]
    fn test_composed_channel_communication() {
        let chan1 = setup_channel_with_protocol("channel1", SessionAction::Receive(Type::Int));
        let chan2 = setup_channel_with_protocol("channel2", SessionAction::Send(Type::Int));
        ChannelInternal::link_channels(&chan1, &chan2).unwrap();
        let value = Value::Int(42);

        chan1.borrow_mut().send(value.clone()).unwrap();
        assert_eq!(chan2.borrow().queue.len(), 1);
        assert_eq!(chan2.borrow().queue[0], value);
        assert_eq!(chan1.borrow().machine.current, SessionAction::End);
    }

    #[test]
    fn test_protocol_machine_transitions() {
        let mut machine = ProtocolMachine::new(SessionAction::Send(Type::Int));
        machine
            .transition(SessionAction::Receive(Type::Int))
            .unwrap();
        assert_eq!(machine.current, SessionAction::Send(Type::Int).next_state());
        let result = machine.transition(SessionAction::Send(Type::Int));
        assert!(result.is_err());
    }

    #[test]
    fn test_protocol_machine_composition() {
        let machine1 = ProtocolMachine::new(SessionAction::Split(
            Box::new(SessionAction::Send(Type::Int)),
            Box::new(SessionAction::Receive(Type::Int)),
        ));

        let machine2 = ProtocolMachine::new(SessionAction::Merge(
            Box::new(SessionAction::Receive(Type::Int)),
            Box::new(SessionAction::Send(Type::Int)),
        ));

        let _ = ProtocolMachine::validate_composition(&machine1, &machine2);

        let bad_machine = ProtocolMachine::new(SessionAction::End);
        let result = ProtocolMachine::validate_composition(&machine1, &bad_machine);
        assert!(result.is_err());
    }

    #[test]
    fn test_error_conditions() {
        let chan = setup_channel("error_chan");
        let result = chan.borrow_mut().receive();
        assert!(result.is_err());

        let invalid_label = Value::Int(42);
        let mut process = Process::new(Term::Bottom);
        let result =
            ChannelInternal::handle_select(&chan, invalid_label, Term::Bottom, &mut process);
        assert!(result.is_err());

        let composed_chan = setup_channel("composed_chan");
        composed_chan.borrow_mut().composed = true;
        let result = composed_chan.borrow_mut().send(Value::Unit);
        assert!(result.is_err());
    }

    #[test]
    fn test_rec_unfolding() {
        let rec_action = SessionAction::Rec(
            "X".into(),
            Box::new(SessionAction::Split(
                Box::new(SessionAction::Send(Type::Int)),
                Box::new(SessionAction::Var("X".into())),
            )),
        );

        let expected = SessionAction::Split(
            Box::new(SessionAction::Send(Type::Int)),
            Box::new(SessionAction::Rec(
                "X".into(),
                Box::new(SessionAction::Send(Type::Int)),
            )),
        );
        let next = rec_action.next_state();
        assert_eq!(next, expected);
    }

    #[test]
    fn test_recursive_protocol_unfolding() {
        let action = SessionAction::Rec("X".into(), Box::new(SessionAction::Send(Type::Int)));

        let mut machine = ProtocolMachine::new(action);
        match machine.transition(SessionAction::Rec(
            "X".into(),
            Box::new(SessionAction::Receive(Type::Int)),
        )) {
            Ok(_) => {}
            Err(e) => panic!("{}", e),
        }
        assert_eq!(machine.current, SessionAction::End);
    }

    #[test]
    fn test_branching_protocols() {
        let protocol = SessionAction::Select(vec![
            SessionAction::Send(Type::Int),
            SessionAction::Receive(Type::Bool),
        ]);

        let chan = setup_channel_with_protocol("branch", protocol);

        let label = Value::SessionChoice(
            "0".into(),
            Rc::new(RefCell::new(ChannelInternal::new("choice"))),
        );

        let mut process = Process::new(Term::Bottom);

        match ChannelInternal::handle_select(&chan, label.clone(), Term::Bottom, &mut process) {
            Ok(_) => {
                assert_eq!(process.term, Term::Bottom);
            }
            Err(e) => {
                panic!("{}", e);
            }
        }

        let bad_label = Value::SessionChoice(
            "2".into(),
            Rc::new(RefCell::new(ChannelInternal::new("choice"))),
        );
        assert!(
            ChannelInternal::handle_select(&chan, bad_label, Term::Bottom, &mut process).is_err()
        );
    }

    #[test]
    fn test_session_termination_rules() {
        let chan = setup_channel_with_protocol("ended", SessionAction::End);
        assert!(chan.borrow_mut().send(Value::Unit).is_err());
    }
}
