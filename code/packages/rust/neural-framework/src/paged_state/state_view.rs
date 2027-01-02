use super::{format::decode_page, Backing, Error, PageAddress, PagedState};

impl<B: Backing> PagedState<B> {
    /// Verify and lend the weights and optimizer state of one committed V1 page.
    ///
    /// The callback runs only after the complete selected record is verified.
    /// This uses the current manifest's page revision and leaves the cursor,
    /// manifest and page banks unchanged.
    pub fn with_state<T>(
        &mut self,
        page: u16,
        use_state: impl FnOnce(&[f64], &[f64]) -> T,
    ) -> Result<T, Error> {
        self.check_session()?;
        let profile = self.manifest.profile;
        let record = *self
            .manifest
            .pages
            .get(usize::from(page))
            .ok_or(Error::PageIndex)?;
        let address = PageAddress {
            page,
            revision: record.revision,
        };
        let full_extent = profile.page_bytes();
        let mut encoded = vec![0; full_extent];
        self.backing
            .read_page(address, full_extent, &mut encoded)
            .map_err(Error::Backing)?;
        let (weights, optimizer) = decode_page(address, profile, record, &encoded, true)?;
        drop(encoded);
        Ok(use_state(&weights, &optimizer))
    }
}
