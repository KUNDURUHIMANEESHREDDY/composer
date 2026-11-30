"""Requirement-only relational construction, with independent publication gate.

The selected local inference binary receives only the requirement file.
The oracle is used solely by the trusted existing publication verifier.
No model-generated source is executed; the compiler renders fixed templates.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
from publish_relational import publish, read_json

def construct(infer, compiler, model, requirement, oracle, destination):
    requirement = Path(requirement).resolve(strict=True)
    oracle = Path(oracle).resolve(strict=True)
    destination = Path(destination)
    if destination.exists() or destination.is_symlink():
        raise FileExistsError("destination already exists")
    digest = hashlib.sha256(requirement.read_bytes()).hexdigest()
    if requirement.stat().st_size > 8192:
        raise ValueError("requirement exceeds bound")
    with tempfile.TemporaryDirectory(prefix="composer-inferred-app-") as scratch:
        p = subprocess.run([str(Path(infer).resolve(strict=True)), model, str(requirement)],
                           capture_output=True, encoding="utf-8", errors="replace", timeout=240)
        if p.returncode:
            raise RuntimeError("inference failed: " + p.stderr[-3000:])
        if len(p.stdout) > 8 * 1024 * 1024:
            raise ValueError("inference output exceeds bound")
        result = json.loads(p.stdout)
        if result["draft"]["independently_verified"] is not False or result["draft"]["execution_authorized"] is not False:
            raise ValueError("invalid inference assurance")
        if hashlib.sha256(requirement.read_bytes()).hexdigest() != digest:
            raise ValueError("requirement changed during inference")
        schema = Path(scratch) / "model.json"
        schema.write_text(json.dumps(result["model"]), encoding="utf-8")
        # The compiler, not the model, regenerates the application from the typed model.
        proof = publish(compiler, schema, oracle, destination)
        return {"requirement_sha256":digest, "model":result["model"], "verification":proof,
                "published":True, "scope":"bounded relational application; independent acceptance supplied by caller"}

if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for key in ("infer", "compiler", "model", "requirement", "oracle", "destination"):
        p.add_argument(key)
    a = p.parse_args()
    print(json.dumps(construct(a.infer,a.compiler,a.model,a.requirement,a.oracle,a.destination)),flush=True)
