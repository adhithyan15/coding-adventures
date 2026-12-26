- Walk output schemas too. Checking only inputs establishes "cannot supply one"
  while leaving "the view contains none" unchecked; a tool returning
  `{agent_id, status}` puts a peer in the agent's view just as surely.
