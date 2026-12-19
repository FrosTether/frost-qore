#!/usr/bin/env python3
import os
import subprocess
import sys
import tkinter as tk
from pathlib import Path
from tkinter import filedialog, messagebox, simpledialog

BIN = Path(__file__).resolve().with_name("qoinlocker")
NOTICE = ("Running Frost-Qore or IceLynx, relaying blocks or hosting Soundforms helps "
          "propagate and verify QOIN. It gives no payout, balance, privileges or future "
          "rewards. Only mining an accepted block earns the normal consensus reward.")


def run(password, *args):
    result = subprocess.run([BIN, *args], input=password + "\n", text=True,
                            capture_output=True, env=dict(os.environ, QDEV_PASSWORD_PIPE="1"))
    if result.returncode:
        raise ValueError(result.stderr.strip())
    return result.stdout.strip()


def choose():
    src = filedialog.askopenfilename(title="Import FrostMint backup")
    if not src:
        return
    try:
        path = Path(src)
        with path.open("rb") as source:
            magic = source.read(8)
        if magic == b"FMPROT01" or path.name.lower().endswith(".prototype.qme"):
            raise ValueError("FMPROT01 prototype cannot be imported on mainnet.")
        if magic != b"FMQRC001" or path.name.lower() in ("wallet.dat", "keys.esc"):
            raise ValueError("Unsupported wallet. Select a FrostMint RC backup (FMQRC001).")
        pw = simpledialog.askstring("Local unlock", "Backup passphrase", show="*")
        if not pw:
            return
        owner = run(pw, "rc-preview", src)
        if not messagebox.askokcancel("Confirm import", f"QOIN mainnet candidate • ML-DSA-65\nPublic receive ID\n{owner}\n\nSave encrypted wallet locally?"):
            return
        folder = Path.home() / ".local/share/QoinLocker/rc"
        folder.mkdir(mode=0o700, parents=True, exist_ok=True)
        dst = folder / (owner + ".qme")
        run(pw, "rc-import", src, owner, dst)
        receive.set(owner)
        messagebox.showinfo("Imported", str(dst))
    except (ValueError, OSError) as error:
        messagebox.showerror("Import declined", str(error))


def create():
    dst = filedialog.asksaveasfilename(title="New FrostMint RC backup", defaultextension=".qme")
    if not dst:
        return
    pw = simpledialog.askstring("New local backup", "Passphrase (12+ bytes)", show="*")
    if not pw or pw != simpledialog.askstring("Confirm", "Repeat passphrase", show="*"):
        return
    try:
        receive.set(run(pw, "rc-new", dst))
    except (ValueError, OSError) as error:
        messagebox.showerror("Creation declined", str(error))


if __name__ == "__main__":
    app = tk.Tk()
    app.title("My.Qoin • Release candidate")
    app.configure(bg="#080b10", padx=32, pady=30)
    tk.Label(app, text="My.Qoin", font=("Sans", 24, "bold"), bg="#080b10", fg="#00e5ff").pack(anchor="w")
    tk.Label(app, text="QOIN mainnet candidate   /   Offline   /   Test keys only", bg="#080b10", fg="white").pack(anchor="w", pady=12)
    for label, action in [("Import FrostMint backup", choose), ("Create encrypted RC backup", create)]:
        tk.Button(app, text=label, command=action, pady=8).pack(fill="x", pady=5)
    receive = tk.StringVar(value="New public receive ID will appear here")
    tk.Entry(app, textvariable=receive, state="readonly", width=68, font="TkFixedFont").pack(pady=10)
    tk.Label(app, text=NOTICE, wraplength=510, justify="left", fg="white", bg="#080b10").pack()
    if "--import" in sys.argv:
        app.after(100, choose)
    app.mainloop()
