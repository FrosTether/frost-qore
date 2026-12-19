"""Run cargo's WASI integration test module on an independent 32-bit target."""
from pathlib import Path
import wasmtime as w
config=w.WasiConfig()
config.argv=["vectors","--test-threads=1"]
config.inherit_stdout()
config.inherit_stderr()
engine=w.Engine()
store=w.Store(engine)
store.set_wasi(config)
linker=w.Linker(engine)
linker.define_wasi()
path=max(Path("target/wasm32-wasip1/debug/deps").glob("vectors-*.wasm"),key=lambda p:p.stat().st_mtime)
module=w.Module.from_file(engine,str(path))
instance=linker.instantiate(store,module)
try:
    instance.exports(store)["_start"](store)
except w.ExitTrap as e:
    raise SystemExit(e.code)
