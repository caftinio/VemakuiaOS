"""Automation gate helper."""
import os


def session_problem():
    if os.environ.get("VEMAKUIA_AUTOMATION") or os.environ.get("VEMAKUIA_AGENT_READONLY"):
        return "automation session"
    return None
