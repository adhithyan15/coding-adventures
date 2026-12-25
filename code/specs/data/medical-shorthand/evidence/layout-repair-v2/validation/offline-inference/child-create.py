import json
import sys
from pathlib import Path
from runtime import Native
from mycin_session.app import create
r=create(Path(sys.argv[1]),Path(sys.argv[2]),Path(sys.argv[3]),
         Native(Path(sys.argv[5]),Path(sys.argv[6])),clinical_root=Path(sys.argv[4]),
         domain_name="bacteremia",catalog_path=Path("source_synth/catalog.json"),reader_mode="single_pass")
print(json.dumps({"reader":r["reader"],"new_model_calls":r["new_model_calls"],
                  "clinical_validation":False,"numpy_loaded":"numpy" in sys.modules,
                  "jax_loaded":any(n=="jax" or n.startswith("jax.") for n in sys.modules)}))
