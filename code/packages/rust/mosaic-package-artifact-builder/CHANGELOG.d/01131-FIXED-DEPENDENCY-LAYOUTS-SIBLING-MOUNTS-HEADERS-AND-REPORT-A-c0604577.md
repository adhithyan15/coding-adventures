### Fixed — dependency layouts: sibling mounts, headers and report attribution (#23294)

A dependency that mounted a sibling by bare name failed as an unknown node,
and the sibling's state names went unchecked; its mounts are now qualified as
at the top level. A layout whose header names another component is refused. A
state report no longer lets a part name inside one layout explain a part of
another.
