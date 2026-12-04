use std::any::type_name;
use std::fmt::{Debug, Display};
use std::marker::PhantomData;
use std::panic::Location;

pub use escalation_macros::{Classify, classify};
#[cfg(feature = "serde")]
use serde::Serialize;
use thiserror::Error;

#[doc(hidden)]
#[macro_export]
macro_rules! wrapping {
    (_) => {
        None
    };
    ($val:expr) => {
        Some($val)
    };
}

#[derive(Error, Debug, Clone, Copy)]
#[cfg_attr(feature = "serde", derive(Serialize))]
#[error("{path}:{fn_name}:{line}:{col}")]
pub struct ErrorInfo {
    pub error_type_name: &'static str,
    pub path: &'static str,
    pub fn_name: &'static str,
    pub line: u32,
    pub col: u32,
    pub expr: &'static str,
    pub tag: &'static str,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize))]
pub struct ErrorCause {
    pub display: String,
    pub debug: String,
    pub error_type_name: &'static str,
}

pub trait Classify<T> {
    fn classify(error: T) -> Self;
}

#[doc(hidden)]
pub struct DecomposedWithClassify<T> {
    cause: ErrorCause,
    trace: Vec<ErrorInfo>,
    classified: T,
}

#[doc(hidden)]
pub struct Decomposed<T> {
    cause: ErrorCause,
    trace: Vec<ErrorInfo>,
    phantom: PhantomData<T>,
}

#[doc(hidden)]
pub trait Decompose<T>: Classify<T> + Sized
where
    T: Display + Debug,
{
    fn decompose(error: T) -> Decomposed<Self> {
        let cause = ErrorCause {
            display: error.to_string(),
            debug: format!("{error:?}"),
            error_type_name: type_name::<T>(),
        };

        Decomposed {
            cause,
            trace: Vec::new(),
            phantom: PhantomData,
        }
    }

    fn decompose_with_classify(error: T) -> DecomposedWithClassify<Self> {
        let cause = ErrorCause {
            display: error.to_string(),
            debug: format!("{error:?}"),
            error_type_name: type_name::<T>(),
        };

        DecomposedWithClassify {
            cause,
            trace: Vec::new(),
            classified: Self::classify(error),
        }
    }
}

#[derive(Debug)]
pub struct Report<E> {
    inner: E,
    context: Box<Context>,
}

#[derive(Debug)]
struct Context {
    cause: ErrorCause,
    trace: Vec<ErrorInfo>,
}

impl<E> Report<E> {
    pub fn new(top: E, cause: ErrorCause, trace: Vec<ErrorInfo>) -> Self {
        let context = Box::new(Context { cause, trace });

        Self {
            inner: top,
            context,
        }
    }

    /// alias of `new` function.
    pub fn from_parts(top: E, cause: ErrorCause, trace: Vec<ErrorInfo>) -> Self {
        let context = Box::new(Context { cause, trace });

        Self {
            inner: top,
            context,
        }
    }

    pub fn handle(self) -> (E, ErrorCause, Vec<ErrorInfo>) {
        let Self { inner, context } = self;
        let Context { cause, trace } = *context;

        (inner, cause, trace)
    }

    /// alias of `handle` method.
    pub fn into_parts(self) -> (E, ErrorCause, Vec<ErrorInfo>) {
        let Self { inner, context } = self;
        let Context { cause, trace } = *context;

        (inner, cause, trace)
    }

    fn parts(&self) -> (&E, &ErrorCause, &[ErrorInfo]) {
        let Self { inner, context } = self;
        let Context { cause, trace } = &**context;

        (inner, cause, trace)
    }

    /// return reference of the top error of report.
    pub fn peek(&self) -> &E {
        &self.inner
    }

    /// return reference of the cause of report.
    pub fn cause(&self) -> &ErrorCause {
        &self.context.cause
    }

    /// return reference of the trace of report.
    pub fn trace(&self) -> &Vec<ErrorInfo> {
        &self.context.trace
    }

    pub fn summarize(&self) -> String
    where
        E: Display,
    {
        let (inner, cause, trace) = self.parts();

        let trace = trace
            .iter()
            .rev()
            .map(|e| format!("[{}]\t{}", e, e.expr))
            .collect::<Vec<_>>()
            .join("\n| \t");

        format!(
            "Error: {inner}
Cause: {}
Trace:
| ==== surface ====
| \t{}
| ==== root =======",
            cause.display, trace
        )
    }

    pub fn map<T, F>(self, f: F) -> Report<T>
    where
        F: FnOnce(E) -> T,
    {
        let Report { inner, context } = self;

        Report {
            inner: f(inner),
            context,
        }
    }
}

impl<E> Display for Report<E>
where
    E: Display,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.summarize())
    }
}

#[cfg(feature = "serde")]
impl<E> serde::Serialize for Report<E>
where
    E: Display,
{
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;

        let (inner, cause, trace) = self.parts();

        let mut s = serializer.serialize_struct("Report", 3)?;
        s.serialize_field("inner", &inner.to_string())?;
        s.serialize_field("cause", cause)?;
        s.serialize_field("trace", trace)?;
        s.end()
    }
}

pub trait Handleable {
    type ConvertedType;

    fn handle(self) -> Self::ConvertedType;
}

impl<T, E> Handleable for Result<T, Report<E>> {
    type ConvertedType = Result<T, (E, ErrorCause, Vec<ErrorInfo>)>;

    fn handle(self) -> Self::ConvertedType {
        match self {
            Ok(v) => Ok(v),
            Err(r) => {
                let tuple = r.handle();
                Err(tuple)
            }
        }
    }
}

impl<T, U> Classify<Report<T>> for U
where
    U: Classify<T>,
{
    fn classify(report: Report<T>) -> Self {
        Self::classify(report.inner)
    }
}

impl<T, U> Decompose<Report<T>> for U
where
    T: Display + Debug,
    U: Classify<T>,
{
    fn decompose_with_classify(report: Report<T>) -> DecomposedWithClassify<U> {
        let (inner, cause, trace) = report.handle();

        DecomposedWithClassify {
            cause,
            trace,
            classified: U::classify(inner),
        }
    }

    fn decompose(report: Report<T>) -> Decomposed<U> {
        let (_inner, cause, trace) = report.handle();

        Decomposed {
            cause,
            trace,
            phantom: PhantomData,
        }
    }
}

/// deriveマクロ `Classify` でこの構造体の Classify<Unclassified> を生成できるようになっている
pub struct Unclassified<E>(pub E);

impl<E: Display> Display for Unclassified<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<E: Debug> Debug for Unclassified<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<E> From<E> for Unclassified<E> {
    fn from(value: E) -> Self {
        Self(value)
    }
}

pub trait Escalate<E> {
    fn escalate(self, location: ErrorInfo, specified: Option<E>) -> Report<E>;
}

impl<T, U> Escalate<U> for T
where
    T: Display + Debug,
    U: Decompose<T>,
{
    fn escalate(self, location: ErrorInfo, specified: Option<U>) -> Report<U> {
        let (cause, mut trace, classified) = match specified {
            Some(classified) => {
                let Decomposed {
                    cause,
                    trace,
                    phantom: _,
                } = U::decompose(self);

                (cause, trace, classified)
            }
            None => {
                let DecomposedWithClassify {
                    cause,
                    trace,
                    classified,
                } = U::decompose_with_classify(self);

                (cause, trace, classified)
            }
        };

        trace.push(location);

        Report::new(classified, cause, trace)
    }
}

pub trait IntoReport: Sized {
    fn into_report(self) -> Report<Self>;

    fn into_report_with_error_info(self, error_info: ErrorInfo) -> Report<Self>;
}

impl<E> IntoReport for E
where
    E: Display + Debug,
{
    #[track_caller]
    fn into_report(self) -> Report<Self> {
        let location = Location::caller();

        let cause = ErrorCause {
            display: self.to_string(),
            debug: format!("{self:?}"),
            error_type_name: type_name::<E>(),
        };

        Report::new(
            self,
            cause,
            vec![ErrorInfo {
                error_type_name: type_name::<E>(),
                path: location.file(),
                fn_name: "<unknown>",
                line: location.line(),
                col: location.column(),
                expr: "<unknown>",
                tag: "<unknown>",
            }],
        )
    }

    fn into_report_with_error_info(self, error_info: ErrorInfo) -> Report<Self> {
        let cause = ErrorCause {
            display: self.to_string(),
            debug: format!("{self:?}"),
            error_type_name: type_name::<E>(),
        };

        Report::new(self, cause, vec![error_info])
    }
}
