package com.codingadventures.testbootstrap.tfv;

import java.util.List;
import java.util.Objects;
import java.util.Optional;

/**
 * One record line of a TFV v1 file (TF01 section 2.1): an id and its named
 * fields in written order.
 */
public record TfvRecord(String id, List<Field> fields) {

  /** One named field inside a {@link TfvRecord}. */
  public record Field(String name, TfvValue value) {
    public Field {
      Objects.requireNonNull(name, "field name must not be null");
      Objects.requireNonNull(value, "field value must not be null");
    }
  }

  public TfvRecord {
    Objects.requireNonNull(id, "record id must not be null");
    fields = List.copyOf(Objects.requireNonNull(fields, "fields must not be null"));
  }

  /** Returns the value of the field named {@code name}, if present. */
  public Optional<TfvValue> field(String name) {
    for (Field f : fields) {
      if (f.name().equals(name)) {
        return Optional.of(f.value());
      }
    }
    return Optional.empty();
  }
}
