## Resolve CPU operands at their live placement

Read CPU operands from their current binding after local transfers. A freed or reused buffer no longer changes which logical tensor a later operation reads.
