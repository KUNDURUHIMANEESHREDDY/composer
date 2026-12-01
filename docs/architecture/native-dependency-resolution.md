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

## C/C++ package planning

The explicit conan and vcpkg modes require COMPOSER_NATIVE_CPP_IMAGE_ID set
to a reviewed locally available immutable Linux image ID. A Conan cache must
contain approved recipes and profiles; recipe graph evaluation runs only in the
resource-bounded Docker container with network disabled and no host credentials.
A vcpkg cache must contain a reviewed local registry checkout, including its
Git objects and composer-baseline.txt (40-character baseline commit). The image
must contain /usr/local/bin/vcpkg. Manifest mode uses minimum constraints, not
overrides that could suppress transitive version constraints; the plan is
rejected if the requested direct version is not selected. Both produce planning
evidence only, not package installation, complete archive provenance, ABI or
behavioral verification. No independent containment or live Conan/vcpkg result
has been established. Cache copy may exceed the 768 MiB work tmpfs, in which
case resolution must fail, never expand resource limits automatically.

Native acceptance workflow exercises real pip/npm/Go/pkg-config tools and
requires no skips in the selected cases. C++ package-manager live acceptance
requires separately provisioned reviewed caches and images. The 30-repository
Rust behavioral jobs are separate from these resolver tests.
