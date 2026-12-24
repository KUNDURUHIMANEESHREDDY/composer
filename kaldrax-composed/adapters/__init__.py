"""Kaldrax composed capability adapters.

Each submodule wraps one acquired third-party capability (see ADAPTER_MANIFEST.md)
and maps its real upstream interface onto the Kaldrax shared data contracts defined
in shared_contracts.py. Adapters are dependency-injected (their upstream handle is a
constructor argument), translate upstream errors into Kaldrax error types
(error_propagation.py), and keep per-capability state in state_management.py.

No upstream build scripts are executed and no host packages are installed by these
modules; they import only the upstream packages as declared imports.
"""
