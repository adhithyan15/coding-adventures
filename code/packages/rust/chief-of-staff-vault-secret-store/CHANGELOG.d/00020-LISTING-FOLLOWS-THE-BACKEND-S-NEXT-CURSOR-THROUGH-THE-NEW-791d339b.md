- Listing follows the backend's `next_cursor` through the new
  `SealedStore::list_page`, and never treats a short page as the end.
  `storage-fs` can return a short page with more records still to come.
