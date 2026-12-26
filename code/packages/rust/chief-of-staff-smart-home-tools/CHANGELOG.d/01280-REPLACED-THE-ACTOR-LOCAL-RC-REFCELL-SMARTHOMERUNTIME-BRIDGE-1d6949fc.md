- Replaced the actor-local `Rc<RefCell<SmartHomeRuntime>>` bridge with a
  thread-safe adapter over `SmartHomeControllerRuntime`; every Chief tool
  invocation now serializes, durably commits, and publishes its runtime and
  audit changes through the shared controller authority, including audit state
  produced by denied calls.
