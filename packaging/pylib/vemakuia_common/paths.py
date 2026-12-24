"""XDG path helpers."""
import os


def config_dir(app: str) -> str:
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")
    return os.path.join(base, "vemakuia", app)
