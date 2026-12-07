import config from "./forme.config.ts";

// Package build tests use a fixed activity feed to check the factory's DOM
// without writing into the shared live data directory.
export default {
  ...config,
  stages: config.stages.map(instance => {
    if (instance.id !== "render") return instance;
    if (typeof instance.config !== "object" || instance.config === null) {
      throw new Error("Products render stage requires an object configuration");
    }
    return { ...instance, config: { ...instance.config, activityDir: "test-fixtures/activity" } };
  }),
};
