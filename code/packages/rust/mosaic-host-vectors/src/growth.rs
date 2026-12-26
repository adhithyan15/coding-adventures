//! Doctests only: each vocabulary that will grow is `#[non_exhaustive]`.
//!
//! For every such enum, a `match` naming all of today's variants must **not**
//! compile outside this crate, so that adding a variant breaks no consumer.
//! The same `match` with a `_` arm does compile, which shows that the first
//! one fails for that reason and not for a misspelt name.
//!
//! ## `Profile`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::schema::Profile;
//! fn check(value: Profile) {
//!     match value {
//!         Profile::AndroidPhone => {}
//!         Profile::AndroidTablet => {}
//!         Profile::IosPhone => {}
//!         Profile::Ipados => {}
//!         Profile::Macos => {}
//!         Profile::Windows => {}
//!         Profile::LinuxQt => {}
//!         Profile::FlutterAndroidPhone => {}
//!         Profile::FlutterIosPhone => {}
//!         Profile::FlutterMacos => {}
//!         Profile::FlutterWindows => {}
//!         Profile::FlutterLinux => {}
//!         Profile::WebDesktop => {}
//!         Profile::WebMobile => {}
//!         Profile::NativeLinux => {}
//!         Profile::NativeMacos => {}
//!         Profile::NativeWindows => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::schema::Profile;
//! fn check(value: Profile) {
//!     match value {
//!         Profile::AndroidPhone => {}
//!         Profile::AndroidTablet => {}
//!         Profile::IosPhone => {}
//!         Profile::Ipados => {}
//!         Profile::Macos => {}
//!         Profile::Windows => {}
//!         Profile::LinuxQt => {}
//!         Profile::FlutterAndroidPhone => {}
//!         Profile::FlutterIosPhone => {}
//!         Profile::FlutterMacos => {}
//!         Profile::FlutterWindows => {}
//!         Profile::FlutterLinux => {}
//!         Profile::WebDesktop => {}
//!         Profile::WebMobile => {}
//!         Profile::NativeLinux => {}
//!         Profile::NativeMacos => {}
//!         Profile::NativeWindows => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `Role`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::schema::Role;
//! fn check(value: Role) {
//!     match value {
//!         Role::Button => {}
//!         Role::Link => {}
//!         Role::Text => {}
//!         Role::Heading => {}
//!         Role::TextField => {}
//!         Role::Checkbox => {}
//!         Role::Radio => {}
//!         Role::Switch => {}
//!         Role::Slider => {}
//!         Role::List => {}
//!         Role::ListItem => {}
//!         Role::Table => {}
//!         Role::Row => {}
//!         Role::Cell => {}
//!         Role::Dialog => {}
//!         Role::Navigation => {}
//!         Role::Region => {}
//!         Role::Image => {}
//!         Role::Status => {}
//!         Role::Alert => {}
//!         Role::Group => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::schema::Role;
//! fn check(value: Role) {
//!     match value {
//!         Role::Button => {}
//!         Role::Link => {}
//!         Role::Text => {}
//!         Role::Heading => {}
//!         Role::TextField => {}
//!         Role::Checkbox => {}
//!         Role::Radio => {}
//!         Role::Switch => {}
//!         Role::Slider => {}
//!         Role::List => {}
//!         Role::ListItem => {}
//!         Role::Table => {}
//!         Role::Row => {}
//!         Role::Cell => {}
//!         Role::Dialog => {}
//!         Role::Navigation => {}
//!         Role::Region => {}
//!         Role::Image => {}
//!         Role::Status => {}
//!         Role::Alert => {}
//!         Role::Group => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `State`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::schema::State;
//! fn check(value: State) {
//!     match value {
//!         State::Disabled => {}
//!         State::Selected => {}
//!         State::Expanded => {}
//!         State::Checked => {}
//!         State::Mixed => {}
//!         State::Busy => {}
//!         State::Invalid => {}
//!         State::ReadOnly => {}
//!         State::Required => {}
//!         State::Hidden => {}
//!         State::Focused => {}
//!         State::Sensitive => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::schema::State;
//! fn check(value: State) {
//!     match value {
//!         State::Disabled => {}
//!         State::Selected => {}
//!         State::Expanded => {}
//!         State::Checked => {}
//!         State::Mixed => {}
//!         State::Busy => {}
//!         State::Invalid => {}
//!         State::ReadOnly => {}
//!         State::Required => {}
//!         State::Hidden => {}
//!         State::Focused => {}
//!         State::Sensitive => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `Action`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::schema::Action;
//! fn check(value: Action) {
//!     match value {
//!         Action::Invoke => {}
//!         Action::SetValue => {}
//!         Action::Increment => {}
//!         Action::Decrement => {}
//!         Action::Toggle => {}
//!         Action::Select => {}
//!         Action::Focus => {}
//!         Action::ScrollIntoView => {}
//!         Action::Expand => {}
//!         Action::Collapse => {}
//!         Action::Dismiss => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::schema::Action;
//! fn check(value: Action) {
//!     match value {
//!         Action::Invoke => {}
//!         Action::SetValue => {}
//!         Action::Increment => {}
//!         Action::Decrement => {}
//!         Action::Toggle => {}
//!         Action::Select => {}
//!         Action::Focus => {}
//!         Action::ScrollIntoView => {}
//!         Action::Expand => {}
//!         Action::Collapse => {}
//!         Action::Dismiss => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `Lifecycle`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::schema::Lifecycle;
//! fn check(value: Lifecycle) {
//!     match value {
//!         Lifecycle::Opened => {}
//!         Lifecycle::Foregrounded => {}
//!         Lifecycle::Backgrounded => {}
//!         Lifecycle::CloseRequested => {}
//!         Lifecycle::Restored => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::schema::Lifecycle;
//! fn check(value: Lifecycle) {
//!     match value {
//!         Lifecycle::Opened => {}
//!         Lifecycle::Foregrounded => {}
//!         Lifecycle::Backgrounded => {}
//!         Lifecycle::CloseRequested => {}
//!         Lifecycle::Restored => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `Step`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::schema::Step;
//! fn check(value: Step) {
//!     match value {
//!         Step::Event { .. } => {}
//!         Step::Act { .. } => {}
//!         Step::Remove { .. } => {}
//!         Step::Advance { .. } => {}
//!         Step::Back => {}
//!         Step::Lifecycle(_) => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::schema::Step;
//! fn check(value: Step) {
//!     match value {
//!         Step::Event { .. } => {}
//!         Step::Act { .. } => {}
//!         Step::Remove { .. } => {}
//!         Step::Advance { .. } => {}
//!         Step::Back => {}
//!         Step::Lifecycle(_) => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `ErrorKind`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::parse::ErrorKind;
//! fn check(value: ErrorKind) {
//!     match value {
//!         ErrorKind::TooLarge => {}
//!         ErrorKind::NotUtf8 => {}
//!         ErrorKind::Json(..) => {}
//!         ErrorKind::StringTooLong => {}
//!         ErrorKind::DuplicateKey => {}
//!         ErrorKind::WrongType => {}
//!         ErrorKind::Missing => {}
//!         ErrorKind::UnknownField => {}
//!         ErrorKind::BadName => {}
//!         ErrorKind::UnknownWord => {}
//!         ErrorKind::TooMany => {}
//!         ErrorKind::Empty => {}
//!         ErrorKind::Repeated => {}
//!         ErrorKind::OutOfRange => {}
//!         ErrorKind::Contradiction => {}
//!         ErrorKind::MixedClasses => {}
//!         ErrorKind::AgentUnobserved => {}
//!         ErrorKind::UnknownVersion => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::parse::ErrorKind;
//! fn check(value: ErrorKind) {
//!     match value {
//!         ErrorKind::TooLarge => {}
//!         ErrorKind::NotUtf8 => {}
//!         ErrorKind::Json(..) => {}
//!         ErrorKind::StringTooLong => {}
//!         ErrorKind::DuplicateKey => {}
//!         ErrorKind::WrongType => {}
//!         ErrorKind::Missing => {}
//!         ErrorKind::UnknownField => {}
//!         ErrorKind::BadName => {}
//!         ErrorKind::UnknownWord => {}
//!         ErrorKind::TooMany => {}
//!         ErrorKind::Empty => {}
//!         ErrorKind::Repeated => {}
//!         ErrorKind::OutOfRange => {}
//!         ErrorKind::Contradiction => {}
//!         ErrorKind::MixedClasses => {}
//!         ErrorKind::AgentUnobserved => {}
//!         ErrorKind::UnknownVersion => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `FailureKind`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::run::FailureKind;
//! fn check(value: FailureKind) {
//!     match value {
//!         FailureKind::WrongDriver => {}
//!         FailureKind::Refused => {}
//!         FailureKind::Broke => {}
//!         FailureKind::Panicked => {}
//!         FailureKind::TimedOut => {}
//!         FailureKind::ObservationTooLarge => {}
//!         FailureKind::WrongActor => {}
//!         FailureKind::Dispatched => {}
//!         FailureKind::PortCalls => {}
//!         FailureKind::Props => {}
//!         FailureKind::NodeMissing => {}
//!         FailureKind::NodeUnexpected => {}
//!         FailureKind::ModesDisagree => {}
//!         FailureKind::Outcome => {}
//!         FailureKind::Snapshot => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::run::FailureKind;
//! fn check(value: FailureKind) {
//!     match value {
//!         FailureKind::WrongDriver => {}
//!         FailureKind::Refused => {}
//!         FailureKind::Broke => {}
//!         FailureKind::Panicked => {}
//!         FailureKind::TimedOut => {}
//!         FailureKind::ObservationTooLarge => {}
//!         FailureKind::WrongActor => {}
//!         FailureKind::Dispatched => {}
//!         FailureKind::PortCalls => {}
//!         FailureKind::Props => {}
//!         FailureKind::NodeMissing => {}
//!         FailureKind::NodeUnexpected => {}
//!         FailureKind::ModesDisagree => {}
//!         FailureKind::Outcome => {}
//!         FailureKind::Snapshot => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `NotLive`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::run::NotLive;
//! fn check(value: NotLive) {
//!     match value {
//!         NotLive::ProfileNotListed => {}
//!         NotLive::NoDriver => {}
//!         NotLive::Unavailable => {}
//!         NotLive::Unsupported => {}
//!         NotLive::MixedClasses => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::run::NotLive;
//! fn check(value: NotLive) {
//!     match value {
//!         NotLive::ProfileNotListed => {}
//!         NotLive::NoDriver => {}
//!         NotLive::Unavailable => {}
//!         NotLive::Unsupported => {}
//!         NotLive::MixedClasses => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `DriveError`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::run::DriveError;
//! fn check(value: DriveError) {
//!     match value {
//!         DriveError::Unavailable => {}
//!         DriveError::Unsupported => {}
//!         DriveError::Refused => {}
//!         DriveError::Failed => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::run::DriveError;
//! fn check(value: DriveError) {
//!     match value {
//!         DriveError::Unavailable => {}
//!         DriveError::Unsupported => {}
//!         DriveError::Refused => {}
//!         DriveError::Failed => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `StepOutcome`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::schema::StepOutcome;
//! fn check(value: StepOutcome) {
//!     match value {
//!         StepOutcome::Done => {}
//!         StepOutcome::RefusedDisabled => {}
//!         StepOutcome::Stale => {}
//!         StepOutcome::Blocked => {}
//!         StepOutcome::NeedsConfirmation => {}
//!         StepOutcome::OutOfGrant => {}
//!         StepOutcome::BudgetExceeded => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::schema::StepOutcome;
//! fn check(value: StepOutcome) {
//!     match value {
//!         StepOutcome::Done => {}
//!         StepOutcome::RefusedDisabled => {}
//!         StepOutcome::Stale => {}
//!         StepOutcome::Blocked => {}
//!         StepOutcome::NeedsConfirmation => {}
//!         StepOutcome::OutOfGrant => {}
//!         StepOutcome::BudgetExceeded => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `TextClass`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::schema::TextClass;
//! fn check(value: TextClass) {
//!     match value {
//!         TextClass::User => {}
//!         TextClass::Remote => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::schema::TextClass;
//! fn check(value: TextClass) {
//!     match value {
//!         TextClass::User => {}
//!         TextClass::Remote => {}
//!         _ => {}
//!     }
//! }
//! ```
//!
//! ## `Risk`
//!
//! ```compile_fail,E0004
//! use mosaic_host_vectors::schema::Risk;
//! fn check(value: Risk) {
//!     match value {
//!         Risk::Safe => {}
//!         Risk::Mutating => {}
//!         Risk::Irreversible => {}
//!     }
//! }
//! ```
//!
//! ```
//! use mosaic_host_vectors::schema::Risk;
//! fn check(value: Risk) {
//!     match value {
//!         Risk::Safe => {}
//!         Risk::Mutating => {}
//!         Risk::Irreversible => {}
//!         _ => {}
//!     }
//! }
//! ```
