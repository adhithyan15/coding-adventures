### Security

- Charge the fieldset lists of each form control and of each nested fieldset to
  the projection budget, without walking or sorting them first.

### Changed

- `fieldset_ids` and `fieldset_legends` of the form control and association
  descriptors list the fieldsets **around** the control that have the same form
  owner as it, outermost first. (The HTML standard's `fieldset.elements` does
  not look at form owners; these lists do.) A control outside a fieldset no
  longer inherits it by sharing an id or name with one inside, and a control
  with neither is now listed.
