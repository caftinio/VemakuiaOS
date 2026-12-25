"""Package staging implementation for `install.py --system --destdir DIR`."""
import os
import shutil
import subprocess
import sys
import tempfile


def data_home() -> str:
    return os.environ.get("XDG_DATA_HOME") or os.path.join(os.path.expanduser("~"), ".local", "share")


class Installer:
    def __init__(self, app: str, here: str = "", state_file: str = "", quiet: bool = False):
        self.app = app
        self.here = here
        self.state_file = state_file
        self.quiet = quiet


class Stage:
    def __init__(self, app: str, destdir: str, here: str = ""):
        self.app = app
        self.destdir = os.path.abspath(destdir)
        self.here = here
        self.files: list[str] = []
        self._scratch_root = tempfile.mkdtemp(prefix=f"{app}-stage-")

    def path(self, abs_path: str) -> str:
        rel = abs_path.lstrip("/")
        target = os.path.abspath(os.path.join(self.destdir, rel))
        if not (target + os.sep).startswith(self.destdir + os.sep) and target != self.destdir:
            raise SystemExit(f"Stage path escapes destdir: {abs_path}")
        return target

    def write(self, abs_path: str, data, mode: int = 0o644) -> str:
        out = self.path(abs_path)
        os.makedirs(os.path.dirname(out), exist_ok=True)
        raw = data.encode("utf-8") if isinstance(data, str) else data
        with open(out, "wb") as f:
            f.write(raw)
        os.chmod(out, mode)
        self.files.append(abs_path)
        return out

    def file(self, abs_path: str, src_path: str, mode: int = 0o644) -> str:
        out = self.path(abs_path)
        os.makedirs(os.path.dirname(out), exist_ok=True)
        shutil.copy2(src_path, out)
        os.chmod(out, mode)
        self.files.append(abs_path)
        return out

    def scratch(self, name: str) -> str:
        d = os.path.join(self._scratch_root, name)
        os.makedirs(d, exist_ok=True)
        return d

    def build(self, argv: list[str]) -> None:
        subprocess.run(argv, check=True)

    def cleanup(self) -> None:
        shutil.rmtree(self._scratch_root, ignore_errors=True)


def main_flags(argv, install_fn, undo_fn=None, status_fn=None, system=None, app=""):
    args = list(argv)
    if "--system" in args:
        if system is None:
            print("error: --system is not supported", file=sys.stderr)
            return 2
        dest = ""
        for i, a in enumerate(args):
            if a == "--destdir" and i + 1 < len(args):
                dest = args[i + 1]
                break
            if a.startswith("--destdir="):
                dest = a.split("=", 1)[1]
                break
        if not dest:
            print("usage: install.py --system --destdir DIR", file=sys.stderr)
            return 2
        st = Stage(app, dest)
        try:
            return system(st)
        finally:
            st.cleanup()
    if "--status" in args:
        return status_fn()
    if "--undo" in args:
        return undo_fn()
    return install_fn()
