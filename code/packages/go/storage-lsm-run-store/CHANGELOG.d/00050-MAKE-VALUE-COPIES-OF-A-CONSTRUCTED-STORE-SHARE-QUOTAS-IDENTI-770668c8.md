- Make value copies of a constructed Store share quotas, identifier high-water,
  ownership records, readers, and close state; handles retain their issuing
  owner if an exported Store wrapper is reassigned.
