# -*- coding: utf-8 -*-
"""Placeholder left by ``visusys-cli.exe codesys uninstall``.

CODESYS numbers Script Commands by their position in config.json and binds
toolbar buttons to that position. This entry keeps the slot VisuSYS used so
that the buttons of other tools listed after it keep working. It does
nothing else; it disappears automatically once no later entry depends on it
(or when VisuSYS is installed again, which reuses the slot).
"""
from __future__ import print_function


def main():
    msg = (u"VisuSYS was uninstalled. This placeholder only keeps other "
           u"Script Commands (and their toolbar buttons) in place.")
    try:
        system.ui.info(msg)  # noqa: F821  (ScriptEngine global)
    except Exception:
        print(msg)


if __name__ == "__main__":
    main()
