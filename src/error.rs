use crate::channel::SessionAction;
use crate::syntax::{CmlTerm, Type};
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
    MissingTypeAnnotation,
    MissingAnnotationForChannel(String),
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
    ExpectedRecursiveLambda,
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
    EmptyBranchSet,
    ValueNotInBranch(CmlTerm),
    AddressIsRuntimeOnly,
    NonPure,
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
    ExpectedSelect,
    ExpectedOffer,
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
    ChannelPending(String),
    DisconnectedChannel(String),
    InvalidBranchLabel(String),
    UndefinedSessionVar(String),
}

#[derive(Debug)]
pub enum ArenaError {
    InvalidJustification,
    InvalidNode(usize),
    InvalidPlayerSequence(usize),
    OrphanNode(usize),
    MissingCausalParent
}

#[derive(Debug)]
pub enum ParserError {
    UnexpectedEof {
        file: String,
        line: usize,
        column: usize
    },
    UnexpectedToken {
        file: String,
        expected: String,
        found: String,
        line: usize,
        column: usize
    },
    TrailingInput {
        file: String,
        found: String,
        line: usize,
        column: usize
    },
    DuplicateLabel {
        file: String,
        label: String,
        line: usize,
        column: usize
    },
    EmptyBranchSet {
        file: String,
        line: usize,
        column: usize
    },
    InvalidIntLiteral{
        file: String,
        text: String,
        line: usize,
        column: usize
    },
    ExpectedIdent {
        file: String,
        what: &'static str,
        line: usize,
        column: usize
    },
    ExpectedLabel {
        file: String,
        line: usize,
        column: usize
    },
    ExpectedComma {
        file: String,
        line: usize,
        column: usize
    },
    ExpectedCommType {
        file: String,
        line: usize,
        column: usize
    },
    ExpectedEqual {
        file: String,
        line: usize,
        column: usize
    },
    LexError{
        file: String,
        msg: String,
        line: usize,
        column: usize
    },
    IoError {
        file: String,
        msg: String
    },
}

impl Error for SyntaxError {}

impl Error for MemoryError {}

impl Error for SessionError {}

impl Error for ArenaError {}

impl Error for ParserError {}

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
            EmptyBranchSet => write!(f, "Empty branch list"),
            ValueNotInBranch(value) => write!(f, "Value {} not in branch", value),
            UndefinedType(name) => write!(f, "Undefined type: {}", name),
            NonPure => write!(f, "Trying to evaluate a non-pure term as pure"),
            InvalidParallelTerm => write!(f, "Invalid parallel term"),
            MissingTypeAnnotation => write!(f, "Missing type annotation"),
            MissingAnnotationForChannel(name) => write!(f, "Missing type annotation for channel: {}", name),
            AddressIsRuntimeOnly => write!(f, "Address values are only available at runtime"),
            ExpectedRecursiveLambda => write!(f, "Expected a recursive lambda"),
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
            ChannelPending(name) => write!(f, "Channel {} is pending", name),
            DisconnectedChannel(name) => write!(f, "Channel {} is disconnected", name),
            InvalidBranchLabel(label) => write!(f, "Invalid branch label: {}", label),
            ExpectedOffer => write!(f, "Expected an offer action"),
            ExpectedSelect => write!(f, "Expected a select action"),
            UndefinedSessionVar(name) => write!(f, "Undefined session variable: {}", name),
        }
    }
}


impl Display for ArenaError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        use ArenaError::*;
        match self {
            InvalidJustification => write!(f, "Invalid justification"),
            InvalidNode(id) => write!(f, "Invalid node: {}", id),
            InvalidPlayerSequence(id) => write!(f, "Invalid player sequence at node {}", id),
            OrphanNode(id) => write!(f, "Orphan node: {}", id),
            MissingCausalParent => write!(f, "Missing causal parent"),
        }
    }
}

impl Display for ParserError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        use ParserError::*;
        match self {
            UnexpectedEof { file, line, column } =>
                write!(f, "{file}:{line}:{column}: unexpected end of input"),
            UnexpectedToken { expected, found, file, line, column } =>
                write!(f, "{file}:{line}:{column}: expected {expected}, found {found}"),
            TrailingInput { found, file, line, column } =>
                write!(f, "{file}:{line}:{column}: trailing input starting at {found}"),
            DuplicateLabel { label, file, line, column } =>
                write!(f, "{file}:{line}:{column}: duplicate label `{label}`"),
            EmptyBranchSet { file, line, column } =>
                write!(f, "{file}:{line}:{column}: empty branch set"),
            InvalidIntLiteral { text, file, line, column } =>
                write!(f, "{file}:{line}:{column}: invalid integer literal `{text}`"),
            ExpectedIdent { what, file, line, column } =>
                write!(f, "{file}:{line}:{column}: expected {what}"),
            ExpectedLabel { file, line, column } =>
                write!(f, "{file}:{line}:{column}: expected a label"),
            ExpectedComma { file, line, column } =>
                write!(f, "{file}:{line}:{column}: expected a ',' between channel and argument"),
            ExpectedCommType { file, line, column } =>
                write!(f, "{file}:{line}:{column}: expected a <Type> after send/receive"),
            ExpectedEqual { file, line, column } =>
                write!(f, "{file}:{line}:{column}: expected '='"),
            LexError { msg, file, line, column } =>
                write!(f, "{file}:{line}:{column}: {msg}"),
            IoError { file, msg } =>
                write!(f, "{file}: {msg}"),
        }
    }
}

#[derive(Debug)]
pub struct Anyhow(pub &'static str);

impl Error for Anyhow {}
impl Display for Anyhow {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

