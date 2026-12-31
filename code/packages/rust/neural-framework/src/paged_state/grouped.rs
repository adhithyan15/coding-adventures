use super::format::{Manifest, ManifestFormat, PageRecord};
use super::{read_weights, stage_update, Backing, Error, PagedState, Profile, Update};
use std::{error, fmt};

/// Identity of one full-roster update under the bound training contract and dataset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupRequest {
    pub sequence: u64,
    pub fingerprint: [u8; 32],
}

/// A grouped update or one of its underlying state operations failed.
#[derive(Debug)]
pub enum GroupedError {
    State(Error),
    Incomplete { expected: u16, staged: u16 },
    Aborted,
    RosterComplete,
}

impl From<Error> for GroupedError {
    fn from(error: Error) -> Self {
        Self::State(error)
    }
}

impl fmt::Display for GroupedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::State(error) => error.fmt(formatter),
            Self::Incomplete { expected, staged } => {
                write!(formatter, "group staged {staged} of {expected} pages")
            }
            Self::Aborted => formatter.write_str("group has aborted"),
            Self::RosterComplete => formatter.write_str("group already staged the complete roster"),
        }
    }
}

impl error::Error for GroupedError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::State(error) => Some(error),
            _ => None,
        }
    }
}

/// A V2 store that advances all pages through one publication boundary.
pub struct GroupedPagedState<B> {
    state: PagedState<B>,
}

impl<B: Backing> GroupedPagedState<B> {
    /// Create a grouped store by filling one initially zeroed pair at a time.
    pub fn initialize(
        backing: B,
        profile: Profile,
        fill: impl FnMut(u16, &mut [f64], &mut [f64]) -> Result<(), &'static str>,
    ) -> Result<Self, GroupedError> {
        let state = PagedState::initialize_format(backing, profile, ManifestFormat::Grouped, fill)?;
        Ok(Self { state })
    }

    /// Open a V2 manifest. Pages are verified when selected.
    pub fn open(backing: B, profile: Profile) -> Result<Self, GroupedError> {
        let state = PagedState::open_format(backing, profile, ManifestFormat::Grouped)?;
        Ok(Self { state })
    }

    /// Return the acknowledged group cursor.
    pub fn cursor(&self) -> Result<u64, GroupedError> {
        Ok(self.state.cursor()?)
    }

    /// Verify and lend the current committed weights of one page.
    pub fn with_weights<T>(
        &mut self,
        page: u16,
        use_weights: impl FnOnce(&[f64]) -> T,
    ) -> Result<T, GroupedError> {
        Ok(self.state.with_weights(page, use_weights)?)
    }

    /// Stage all pages and publish once, or acknowledge the latest exact
    /// duplicate without page I/O. Callbacks own their external effects.
    pub fn update_all(
        &mut self,
        request: GroupRequest,
        apply: impl FnOnce(&mut Group<'_, B>) -> Result<(), GroupedError>,
    ) -> Result<Update, GroupedError> {
        let cursor = self.state.cursor()?;
        let identity = request.into();
        if self.state.manifest.last == Some(identity) {
            return Ok(Update::AlreadyCommitted);
        }
        if cursor.checked_add(1) != Some(request.sequence) {
            return Err(Error::Sequence.into());
        }

        let profile = self.state.manifest.profile;
        let mut group = Group {
            previous: &self.state.manifest,
            backing: &mut self.state.backing,
            staged: Vec::with_capacity(usize::from(profile.pages)),
            aborted: false,
        };
        apply(&mut group)?;
        group.check_active()?;
        let staged = group.staged.len() as u16;
        if staged != profile.pages {
            return Err(GroupedError::Incomplete {
                expected: profile.pages,
                staged,
            });
        }
        let candidate = Manifest {
            profile,
            format: ManifestFormat::Grouped,
            last: Some(identity),
            pages: group.staged,
        };
        Ok(self.state.publish(candidate)?)
    }
}

/// The exclusive, callback-scoped staging session for a grouped request.
pub struct Group<'a, B> {
    previous: &'a Manifest,
    backing: &'a mut B,
    staged: Vec<PageRecord>,
    aborted: bool,
}

impl<B: Backing> Group<'_, B> {
    /// Lend one page's previous-generation weights, even after staging it.
    pub fn with_previous_weights<T>(
        &mut self,
        page: u16,
        use_weights: impl FnOnce(&[f64]) -> T,
    ) -> Result<T, GroupedError> {
        self.check_active()?;
        // Clear the latch only after the operation and host callback return.
        self.aborted = true;
        let weights = read_weights(self.backing, self.previous, page)?;
        let output = use_weights(&weights);
        self.aborted = false;
        Ok(output)
    }

    /// Transform and stage the next page in ascending order.
    pub fn transform_next(
        &mut self,
        apply: impl FnOnce(u16, &mut [f64], &mut [f64]) -> Result<(), &'static str>,
    ) -> Result<(), GroupedError> {
        self.check_active()?;
        self.aborted = true;
        let page = self.staged.len() as u16;
        if page == self.previous.profile.pages {
            return Err(GroupedError::RosterComplete);
        }
        let record = stage_update(self.backing, self.previous, page, |weights, optimizer| {
            apply(page, weights, optimizer)
        })?;
        self.staged.push(record);
        self.aborted = false;
        Ok(())
    }

    fn check_active(&self) -> Result<(), GroupedError> {
        if self.aborted {
            Err(GroupedError::Aborted)
        } else {
            Ok(())
        }
    }
}
