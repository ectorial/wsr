use std::io::{ErrorKind, Read, Write};

use std::num::NonZeroU64;

use sha2::{Digest as _, Sha256};
use wasmparser::component_types::{ComponentEntityType, ComponentItem};

/// Hashes written bytes and, in Component mode, keeps a growing copy for later validation.
struct Tee {
    hasher: Sha256,
    kept: Option<Vec<u8>>,
}

impl Write for Tee {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.hasher.update(bytes);
        if let Some(kept) = &mut self.kept {
            kept.extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Streams `reader` through SHA-256 with a fixed buffer and compares it with a 64-character
/// lowercase hex `pin`. With `component`, the same bounded bytes are validated as a WebAssembly
/// Component only after the digest matches; with `no_imports`, a valid Component declaring any
/// top-level import is then rejected. `interface` requires a top-level instance export, and
/// `function` a direct function export of that instance, by exact name. Bytes are
/// never loaded or executed, and errors never echo the pin, the input or parser details.
pub(crate) fn verify_sha256(
    reader: impl Read,
    pin: &str,
    max_bytes: Option<NonZeroU64>,
    component: bool,
    no_imports: bool,
    interface: Option<&str>,
    function: Option<&str>,
) -> anyhow::Result<()> {
    if pin.len() != 64 || !pin.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        anyhow::bail!("--sha256 must be 64 lowercase hexadecimal characters");
    }
    let mut tee = Tee {
        hasher: Sha256::new(),
        kept: component.then(Vec::new),
    };
    let mut stream = reader.take(max_bytes.map_or(u64::MAX, NonZeroU64::get));
    let read =
        std::io::copy(&mut stream, &mut tee).map_err(|error| anyhow::anyhow!("read: {error}"))?;
    // Reaching the limit is not EOF. Probe once so a matching prefix cannot pass.
    if stream.limit() == 0 {
        let extra = std::io::copy(&mut stream.into_inner().take(1), &mut std::io::sink())
            .map_err(|error| anyhow::anyhow!("read: {error}"))?;
        anyhow::ensure!(extra == 0, "input exceeds --max-bytes");
    }
    anyhow::ensure!(read > 0, "input is empty; pipe the provider artifact");
    anyhow::ensure!(
        format!("{:x}", tee.hasher.finalize()) == pin,
        "sha256 does not match the pin"
    );
    if let Some(bytes) = tee.kept {
        anyhow::ensure!(
            wasmparser::Parser::is_component(&bytes),
            "input is not a WebAssembly Component"
        );
        let types = wasmparser::Validator::new()
            .validate_all(&bytes)
            .map_err(|_| anyhow::anyhow!("WebAssembly Component validation failed"))?;
        anyhow::ensure!(
            !no_imports || !has_top_level_imports(&bytes),
            "Component has top-level imports"
        );
        if let Some(name) = interface {
            let Some(ComponentItem {
                ty: ComponentEntityType::Instance(instance),
                ..
            }) = types.component_item_for_export(name)
            else {
                anyhow::bail!("Component does not export the required interface instance");
            };
            if let Some(function) = function {
                anyhow::ensure!(
                    matches!(
                        types[*instance].exports.get(function).map(|item| &item.ty),
                        Some(ComponentEntityType::Func(_))
                    ),
                    "required interface instance does not export the required function"
                );
            }
        }
    }
    Ok(())
}

/// Counts import entries of the outermost Component only, skipping nested modules and components.
/// Call only on bytes that already validated, so parse errors cannot occur.
fn has_top_level_imports(bytes: &[u8]) -> bool {
    let mut depth = 0usize;
    for payload in wasmparser::Parser::new(0).parse_all(bytes).flatten() {
        match payload {
            wasmparser::Payload::ModuleSection { .. }
            | wasmparser::Payload::ComponentSection { .. } => depth += 1,
            wasmparser::Payload::End(_) => depth = depth.saturating_sub(1),
            wasmparser::Payload::ComponentImportSection(imports)
                if depth == 0 && imports.count() > 0 =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

pub fn run(
    pin: &str,
    max_bytes: Option<NonZeroU64>,
    component: bool,
    no_imports: bool,
    interface: Option<&str>,
    function: Option<&str>,
) -> anyhow::Result<()> {
    verify_sha256(
        std::io::stdin().lock(),
        pin,
        max_bytes,
        component,
        no_imports,
        interface,
        function,
    )
    .map_err(|error| anyhow::anyhow!("wsr verify-provider: {error}"))?;
    let report = if component {
        format!(
            "sha256: matches pin\ncomponent: binary validates as a WebAssembly Component\n{}{}{}\
             scope: the artifact was not loaded or executed, and its authenticity, identity, \
             protocol and WIT interfaces are not checked\n",
            if no_imports {
                "imports: none declared at the Component's top level\n"
            } else {
                ""
            },
            if interface.is_some() {
                "interface: the required name is a top-level Component instance export\n"
            } else {
                ""
            },
            if function.is_some() {
                "function: the required name is a direct function export of that instance; \
                 its signature is not checked\n"
            } else {
                ""
            },
        )
    } else {
        "sha256: matches pin\nscope: byte digest only; the artifact was not loaded or executed, \
         and its authenticity, identity, protocol and Component validity are not checked\n"
            .to_owned()
    };
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(report.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result.map_err(|error| anyhow::anyhow!("wsr verify-provider: stdout: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_reader_stops_after_one_extra_byte() {
        for component in [false, true] {
            let mut input = std::io::Cursor::new([0; 4096]);
            let error = verify_sha256(
                &mut input,
                &"0".repeat(64),
                NonZeroU64::new(64),
                component,
                false,
                None,
                None,
            )
            .unwrap_err();
            assert_eq!(error.to_string(), "input exceeds --max-bytes");
            assert_eq!(input.position(), 65);
        }
    }
}
