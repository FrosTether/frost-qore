"""Drive the actual Tk file chooser. Use a temporary home and a disposable key."""
import os
import tkinter as tk
import runpy
import tempfile
from pathlib import Path
from unittest.mock import patch

with tempfile.TemporaryDirectory() as d:
    os.environ["HOME"] = d
    m = runpy.run_path("target/release/qoinlocker-ui.py")
    root = tk.Tk()
    password = "test only secret"
    src = Path(d) / "backup.qme"
    owner = m["run"](password, "rc-new", src)

    def select():
        entry = ".__tk_filedialog.contents.f2.ent"
        root.tk.call(entry, "delete", 0, "end")
        root.tk.call(entry, "insert", 0, str(src))
        root.tk.call(".__tk_filedialog.contents.f2.ok", "invoke")

    with patch("tkinter.simpledialog.askstring", return_value=password), \
         patch("tkinter.messagebox.askokcancel", return_value=True) as confirm, \
         patch("tkinter.messagebox.showinfo"), patch("tkinter.messagebox.showerror") as err:
        for _ in range(2):
            root.after(250, select)
            m["choose"]()
        assert owner in confirm.call_args.args[1]
        assert "cannot create" in err.call_args.args[1]
        assert (Path(d) / ".local/share/QoinLocker/rc" / (owner + ".qme")).read_bytes() == src.read_bytes()
        src.write_bytes(b"FMPROT01")
        root.after(250, select)
        m["choose"]()
        assert "prototype" in err.call_args.args[1]
        print("Desktop picker, preview, save, duplicate and prototype rejection passed")
