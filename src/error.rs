use crate::channel::SessionAction;
use crate::syntax::{LinearEnv, Type, Value};
use LinearError::*;
use MemoryError::*;
use SessionError::*;
use SyntaxError::*;
use std::error::Error;
use std::fmt::{Display, Formatter};

#[derive(Debug)]
pub enum SyntaxError {
    UndefinedVariable(String),
    TypeMismatch(Type, Type),
    BranchTypeMismatch(Type, Type),
    ConcurrentAccess(String),
    UndefinedType(String),
    UnsportedValueType,
    ExpectedChannel,
    ExpectedChannelType,
    ChannelTypeMismatch(Type, Type),
    ExpectedSessionChannel,
    ExpectedSessionChoice,
    ExpectedInteger,
    ExpectedFunction,
    ExpectedExponential,
    FunctionTypeMismatch(Type, Type),
    ExpectedFunctionType,
    ExpectedSessionType,
    ExpectedTensorType,
    ExpectedBoolean,
    ExpectedReference,
    ExpectedReferenceType,
    ExpectedExponentialType,
    ExpectedBranch,
    ExpectedPair,
    InvalidParallelTerm,
    EmptyBranchList,
    ValueNotInBranch(Value),
    NonPure,
}

#[derive(Debug)]
pub enum LinearError {
    IncorrectUses(String),
    IncorrectSessionVariableUses(String),
    ChannelAlreadyUsed(String),
    ChannelNotInEnv(String),
    ChannelUnused(String),
    ChannelPending(String),
    ChannelHasMultipleMessages(String),
    CannotReplicate,
    CannotSplitChannelBetweenProcess,
    CannotComposeTypes(Type, Type),
    EnvNotEmpty(LinearEnv),
    InvalidSplit(Value),
}

#[derive(Debug)]
pub enum MemoryError {
    ChannelExists(String),
    ChannelNotDefined(String),
    EmptyChannel(String),
    AddressNotFound(usize),
}

#[derive(Debug)]
pub enum SessionError {
    ProtocolViolation(SessionAction, SessionAction),
    InvalidTransition(SessionAction, SessionAction),
    InvalidBranchSelection(SessionAction, SessionAction),
    BranchCountMismatch(usize, usize),
    ExpectedSendOrReceive,
    ProtocolDoesntAllowOffer,
    ProtocolDoesntAllowSelect,
    InvalidSendOperation,
    InvalidReceiveOperation,
    InvalidSessionChoice,
    InvalidContinuation,
    InvalidComposition(SessionAction, SessionAction),
    CouldntFindPartner(String),
    DualityMismatch(SessionAction, SessionAction),
    AlreadyComposed,
    StackMismatch(usize, usize),
    InvalidRecursion(String),
    IncompleteSession(String, SessionAction),
}

#[derive(Debug)]
pub enum ArenaError {
    InvalidJustification,
    InvalidNode(usize),
    InvalidPlayerSequence(usize),
    OrphanNode(usize),
}

impl Error for SyntaxError {}

impl Error for MemoryError {}

impl Error for LinearError {}

impl Error for SessionError {}

impl Error for ArenaError {}

impl Display for SyntaxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UndefinedVariable(var) => write!(f, "Undefined variable: {}", var),
            TypeMismatch(expected, found) => write!(
                f,
                "Type mismatch: expected {:?}, found {:?}",
                expected, found
            ),
            ChannelTypeMismatch(expected, found) => write!(
                f,
                "Channel type mismatch: expected {:?}, found {:?}",
                expected, found
            ),
            ConcurrentAccess(var) => write!(f, "Concurrent access to variable: {}", var),
            FunctionTypeMismatch(expected, found) => write!(
                f,
                "Function type mismatch: expected {:?}, found {:?}",
                expected, found
            ),
            BranchTypeMismatch(expected, found) => write!(
                f,
                "Branches must have the same type: expected {:?}, found {:?}",
                expected, found
            ),
            ExpectedChannel => write!(f, "Expected a channel"),
            ExpectedChannelType => write!(f, "Expected a channel type"),
            ExpectedSessionChannel => write!(f, "Expected a session channel"),
            ExpectedFunction => write!(f, "Expected a function"),
            ExpectedFunctionType => write!(f, "Expected a function type"),
            ExpectedSessionType => write!(f, "Expected a session type"),
            ExpectedSessionChoice => write!(f, "Expected a session choice"),
            ExpectedTensorType => write!(f, "Expected a tensor type"),
            UnsportedValueType => write!(f, "Unsupported value type"),
            ExpectedBoolean => write!(f, "Expected a boolean"),
            ExpectedInteger => write!(f, "Expected an integer"),
            ExpectedReference => write!(f, "Expected a reference"),
            ExpectedReferenceType => write!(f, "Expected a reference type"),
            ExpectedExponential => write!(f, "Expected an exponential"),
            ExpectedExponentialType => write!(f, "Expected an exponential type"),
            ExpectedBranch => write!(f, "Expected a branch"),
            ExpectedPair => write!(f, "Expected a pair"),
            EmptyBranchList => write!(f, "Empty branch list"),
            ValueNotInBranch(value) => write!(f, "Value {} not in branch", value),
            UndefinedType(name) => write!(f, "Undefined type: {}", name),
            NonPure => write!(f, "Trying to evaluate a non-pure term as pure"),
            InvalidParallelTerm => write!(f, "Invalid parallel term"),
        }
    }
}

impl Display for MemoryError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            ChannelExists(name) => write!(f, "Channel '{}' already exists", name),
            ChannelNotDefined(name) => write!(f, "Channel '{}' not defined", name),
            EmptyChannel(name) => write!(f, "Channel {} is empty", name),
            AddressNotFound(loc) => write!(f, "Address {} not found", loc),
        }
    }
}

impl Display for LinearError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            IncorrectUses(var) => write!(f, "Linear variable {} must be used exactly once", var),
            IncorrectSessionVariableUses(var) => {
                write!(f, "Session variable '{}' must be used exactly once", var)
            }
            ChannelAlreadyUsed(name) => write!(f, "Channel {} already used!", name),
            ChannelNotInEnv(name) => write!(f, "Linear channel {} not in environment", name),
            ChannelUnused(name) => write!(f, "Linear channel {} unused", name),
            ChannelPending(name) => write!(f, "Linear channel {} has a pending message", name),
            ChannelHasMultipleMessages(name) => {
                write!(f, "Linear channel {} has more than one message", name)
            }
            CannotReplicate => write!(f, "Cannot replicate in linear context"),
            CannotSplitChannelBetweenProcess => {
                write!(f, "Cannot split linear channels between processes")
            }
            CannotComposeTypes(t1, t2) => write!(f, "Cannot compose types {} and {}", t1, t2),
            EnvNotEmpty(env) => write!(f, "Linear environment not empty: {:#?}", env),
            InvalidSplit(value) => write!(f, "Invalid split: {}", value),
        }
    }
}

impl Display for SessionError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            ProtocolViolation(expected, found) => write!(
                f,
                "Session protocol violation: expected {:?}, found {:?}",
                expected, found
            ),
            InvalidTransition(s1, s2) => {
                write!(f, "Invalid session transition: {:?} -> {:?}", s1, s2)
            }
            InvalidBranchSelection(expected, found) => write!(
                f,
                "Invalid branch selection: expected {:?}, found {:?}",
                expected, found
            ),
            BranchCountMismatch(expected, found) => write!(
                f,
                "Branch count mismatch: expected {}, found {}",
                expected, found
            ),
            ExpectedSendOrReceive => write!(f, "Expected send or receive action"),
            ProtocolDoesntAllowOffer => write!(f, "Protocol doesn't allow offer"),
            ProtocolDoesntAllowSelect => write!(f, "Protocol doesn't allow select"),
            InvalidSessionChoice => write!(f, "Invalid session choice"),
            InvalidSendOperation => write!(f, "Invalid send operation"),
            InvalidReceiveOperation => write!(f, "Invalid receive operation"),
            InvalidContinuation => write!(f, "Invalid continuation"),
            DualityMismatch(p1, p2) => write!(
                f,
                "Protocol duality mismatch: {:?} is not dual of {:?}",
                p1, p2
            ),
            InvalidComposition(p1, p2) => write!(
                f,
                "Invalid session composition: {:?} cannot be composed with {:?}",
                p1, p2
            ),
            AlreadyComposed => write!(f, "Session already composed"),
            StackMismatch(s1, s2) => write!(f, "Session protocol stack mismatch: {} != {}", s1, s2),
            InvalidRecursion(name) => write!(f, "Invalid recursion: {}", name),
            CouldntFindPartner(name) => write!(f, "Couldn't find partner for {}", name),
            IncompleteSession(name, current) => write!(f, "Incomplete session {}: {:?}", name, current),
        }
    }
}


impl Display for ArenaError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            InvalidJustification => write!(f, "Invalid justification"),
            InvalidNode(id) => write!(f, "Invalid node: {}", id),
            InvalidPlayerSequence(id) => write!(f, "Invalid player sequence at node {}", id),
            OrphanNode(id) => write!(f, "Orphan node: {}", id),
        }
    }
}
