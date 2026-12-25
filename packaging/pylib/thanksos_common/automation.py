"""Automation gate helper."""
import os


def session_problem():
    if os.environ.get("THANKSOS_AUTOMATION") or os.environ.get("THANKSOS_AGENT_READONLY"):
        return "automation session"
    return None
