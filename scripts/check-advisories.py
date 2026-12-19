"""Limited offline RustSec comparison for this lockfile only. Requires Python 3.11+."""
import re,sys,tomllib
from pathlib import Path

def version(s):
    s=s.split("+")[0]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+",s):
        raise ValueError("Unhandled version "+s)
    return tuple(map(int,s.split(".")))

def applies(v,expr):
    for term in expr.split(","):
        match=re.fullmatch(r"(>=|<=|<|>|\^|=)\s*(\d+\.\d+\.\d+)",term.strip())
        if not match:
            raise ValueError("Unhandled constraint "+term)
        op=match[1]
        x=version(match[2])
        i=next((n for n,k in enumerate(x) if k),2)
        if not {"<":v<x,"<=":v<=x,">":v>x,">=":v>=x,"=":v==x,"^":v>=x and x[:i+1]==v[:i+1]}[op]:
            return False
    return True

db=Path(sys.argv[1])/"crates"
if not (db/"fips204"/"RUSTSEC-2026-0682.md").is_file():
    raise SystemExit("Missing or outdated database")
checks=errors=warnings=0
for p in tomllib.loads(Path("Cargo.lock").read_text())["package"]:
    for file in sorted((db/p["name"]).glob("*.md")):
        meta=tomllib.loads(file.read_text().split("```toml")[1].split("```")[0])
        a=meta["advisory"]
        if a.get("withdrawn"):
            continue
        checks+=1
        ranges=meta["versions"]
        if any(applies(version(p["version"]),s) for s in ranges["patched"]+ranges.get("unaffected",[])):
            continue
        print(a["id"],p["name"],p["version"],a.get("informational","review"))
        if "informational" in a:
            warnings+=1
        else:
            errors+=1
print(checks,"package/advisory pairs",errors,"alerts",warnings,"informational")
sys.exit(int(bool(errors)))
