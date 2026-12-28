# Budget regex conversion output before allocating it

- Charge numbered group slots even when captures are discarded and every slot
  will be `None`.
- Check the conservative peak of retained core results plus converted headers
  and group slots with checked arithmetic before conversion starts.
- Reserve destination vectors fallibly and exactly. Insufficient space and
  arithmetic overflow are typed result-budget errors; allocation failure is
  propagated.
- Cover single-match and iteration boundaries in both capture modes, empty
  output, and arithmetic overflow with small fixtures.
