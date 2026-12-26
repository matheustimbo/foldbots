//! Identifiers T3 Code uses. Each one is its own type, so a function that takes a `ThreadId`
//! cannot receive a `ProjectId`.

use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            /// A fresh random id, the shape T3 Code's own clients use.
            pub fn random() -> Self {
                Self(uuid::Uuid::new_v4().to_string())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id!(EnvironmentId);
id!(ProjectId);
id!(ThreadId);
id!(MessageId);
id!(
    /// Names one command. Sending the same id again is how a retry stays a single command.
    CommandId
);
id!(
    /// An upload gets one id, and the stored message gives the file another.
    AttachmentId
);
id!(ProviderInstanceId);
id!(
    /// Names one turn of the agent in a thread.
    RunId
);
id!(
    /// Names a process of the provider that T3 Code keeps open for a thread.
    ProviderSessionId
);
id!(
    /// Names a request a thread waits on, such as an approval or a question.
    RuntimeRequestId
);
id!(
    /// Names one question of a request, unique within it.
    QuestionId
);
