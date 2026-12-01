# Native dependency resolution execution binding

The existing scheduler accepts a manual `resolve_native_dependencies` binding
for an interface decision, with ecosystem, requirements (string-to-string map),
absolute cache path and reviewed_local_cache=true. The operator configures
COMPOSER_NATIVE_PYTHON (absolute trusted Python executable) and
COMPOSER_NATIVE_CACHE_ROOT (absolute root containing dedicated reviewed caches).
The integration crate embeds the repository resolver script at compile time.
Model-assisted binding admission explicitly refuses this operation. The engine
records resolution-only execution evidence, never independent behavioral
verification. Fresh decision IDs prevent reuse across separate resolution
decisions in one scheduler invocation. The report is not yet consumed by the
polyglot build runner; third-party package installation and ABI validation are
separate outstanding gates.

This path uses trusted local tools and reviewed caches. Native Python, npm,
Go, and pkg-config invocation is not OS-network-isolated; native offline
options and source restrictions are not a hostile-input security boundary.
C/C++ recipe evaluation must run inside an independently reviewed,
network-disabled container, not via host Conan recipe execution.
