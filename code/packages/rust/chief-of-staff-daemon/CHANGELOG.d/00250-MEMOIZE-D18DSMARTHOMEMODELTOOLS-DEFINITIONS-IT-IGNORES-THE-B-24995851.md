- Memoize `D18dSmartHomeModelTools::definitions`. It ignores the binding and
  rebuilt the whole 322-entry smart-home catalog once per production tool id,
  measured at 17ms. `ListModelTools` and `CompleteWithTools` already paid that;
  routing a composite by tool name would have made `ExecuteTool` pay it too, on
  a path whose rate a child controls and where the previous gate was a
  ten-element string scan.

