//! Embedded production CV01 codecs for isolated Docker workers.
//!
//! The Python and Node codecs speak CV01 over stdin/stdout and are loaded
//! into `IsolatedWorkerAdapter` for bounded Docker worker execution.
//! No execution, authentication, contract negotiation or transport I/O
//! happens here.

const PYTHON_CV01: &str = include_str!("workers/python/cv01.py");
const NODE_CV01: &str = include_str!("workers/node/cv01.cjs");

/// Embedded production Python CV01 codec source.
pub fn python_cv01_script() -> &'static str {
    PYTHON_CV01
}

/// Embedded production Node CV01 codec source.
pub fn node_cv01_script() -> &'static str {
    NODE_CV01
}
