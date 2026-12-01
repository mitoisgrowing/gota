"""Compatibility entry point for the SVG-based, dependency-free icon generator."""
from pathlib import Path
import subprocess

if __name__ == "__main__":
    subprocess.run(["node", str(Path(__file__).with_name("icon.mjs"))], check=True)
