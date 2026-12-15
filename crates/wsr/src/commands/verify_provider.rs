use std::io::{ErrorKind, Read, Write};

use std::num::NonZeroU64;
use std::path::Path;

use sha2::{Digest as _, Sha256};
use wasmparser::PrimitiveValType;
use wasmparser::component_types::{
    ComponentDefinedType, ComponentEntityType, ComponentFuncType, ComponentItem, ComponentValType,
};
use wasmparser::types::TypesRef;

/// Where the expected digest comes from.
pub enum Pin<'a> {
    Digest(&'a str),
    CompilerFile(&'a Path),
}

/// Experimental pin file. `provider` and `version` are declarations, not verified identity.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CompilerPin {
    provider: String,
    version: String,
    protocol: String,
    sha256: String,
}

const MAX_PIN_BYTES: u64 = 4096;

/// Returns the digest declared by a valid pin file. Errors never echo the path or contents.
fn read_compiler_pin(path: &Path) -> anyhow::Result<String> {
    let bytes = read_pin_file(path).ok_or_else(|| {
        anyhow::anyhow!("--compiler-pin must be a readable regular file of at most 4096 bytes")
    })?;
    // serde also accepts a struct as a JSON array; only an object is a pin.
    serde_json::from_slice::<CompilerPin>(&bytes)
        .ok()
        .filter(|pin| {
            bytes.trim_ascii_start().starts_with(b"{")
                && pin.provider == "wsr-gha"
                && is_canonical_version(&pin.version)
                && pin.protocol == "wsr:provider/compiler@0.1.0"
                && is_sha256_hex(&pin.sha256)
        })
        .map(|pin| pin.sha256)
        .ok_or_else(|| anyhow::anyhow!("--compiler-pin is not a valid compiler pin"))
}

/// Checks the file type before opening, since opening a FIFO could block.
fn read_pin_file(path: &Path) -> Option<Vec<u8>> {
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    let mut options = std::fs::File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.read(true).open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    file.take(MAX_PIN_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_PIN_BYTES).then_some(bytes)
}

/// Exactly `X.Y.Z`, each a u32 without sign or leading zeros.
fn is_canonical_version(version: &str) -> bool {
    version.split('.').count() == 3
        && version
            .split('.')
            .all(|part| part.parse::<u32>().is_ok_and(|n| n.to_string() == part))
}

fn is_sha256_hex(pin: &str) -> bool {
    pin.len() == 64 && pin.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A function the selected interface instance must export directly.
pub(crate) struct RequiredFunction<'a> {
    name: &'a str,
    /// Also require a synchronous function from exactly one `list<u8>` to `list<u8>`.
    byte_signature: bool,
}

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
/// `function` a direct function export of that instance, by exact name and optionally with the
/// byte signature. Bytes are never loaded or executed, and errors never echo the pin, the input or
/// parser details.
pub(crate) fn verify_sha256(
    reader: impl Read,
    pin: &str,
    max_bytes: Option<NonZeroU64>,
    component: bool,
    no_imports: bool,
    interface: Option<&str>,
    function: Option<RequiredFunction<'_>>,
) -> anyhow::Result<()> {
    if !is_sha256_hex(pin) {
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
                let Some(ComponentItem {
                    ty: ComponentEntityType::Func(id),
                    ..
                }) = types[*instance].exports.get(function.name)
                else {
                    anyhow::bail!(
                        "required interface instance does not export the required function"
                    );
                };
                anyhow::ensure!(
                    !function.byte_signature || has_byte_signature(types.as_ref(), &types[*id]),
                    "required function is not a synchronous function from one list<u8> to list<u8>"
                );
            }
        }
    }
    Ok(())
}

/// Whether `function` is synchronous with one `list<u8>` parameter, whatever its label, and a
/// `list<u8>` result.
fn has_byte_signature(types: TypesRef<'_>, function: &ComponentFuncType) -> bool {
    let is_u8 = |ty: ComponentValType| match ty {
        ComponentValType::Primitive(primitive) => primitive == PrimitiveValType::U8,
        ComponentValType::Type(id) => matches!(
            types[id],
            ComponentDefinedType::Primitive(PrimitiveValType::U8)
        ),
    };
    let is_byte_list = |ty: ComponentValType| {
        matches!(ty, ComponentValType::Type(id)
            if matches!(types[id], ComponentDefinedType::List { element, .. } if is_u8(element)))
    };
    !function.async_
        && matches!(&*function.params, [(_, param)] if is_byte_list(*param))
        && function.result.is_some_and(is_byte_list)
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
    pin: Pin<'_>,
    max_bytes: Option<NonZeroU64>,
    component: bool,
    no_imports: bool,
    interface: Option<&str>,
    function: Option<&str>,
    byte_signature: bool,
) -> anyhow::Result<()> {
    let (digest, declarations) = match pin {
        Pin::Digest(digest) => (digest.to_owned(), ""),
        Pin::CompilerFile(path) => (
            read_compiler_pin(path)
                .map_err(|error| anyhow::anyhow!("wsr verify-provider: {error}"))?,
            "pin: provider and version are declarations only, not checked against the artifact\n",
        ),
    };
    verify_sha256(
        std::io::stdin().lock(),
        &digest,
        max_bytes,
        component,
        no_imports,
        interface,
        function.map(|name| RequiredFunction {
            name,
            byte_signature,
        }),
    )
    .map_err(|error| anyhow::anyhow!("wsr verify-provider: {error}"))?;
    let report = if component {
        format!(
            "sha256: matches pin\ncomponent: binary validates as a WebAssembly Component\n{}{}{}\
             scope: the artifact was not loaded or executed, and its authenticity, identity, \
             {} are not checked\n",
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
            if byte_signature {
                "function: the required name is a direct function export of that instance\n\
                 signature: synchronous, exactly one list<u8> parameter (any label), \
                 list<u8> result\n"
            } else if function.is_some() {
                "function: the required name is a direct function export of that instance; \
                 its signature is not checked\n"
            } else {
                ""
            },
            if byte_signature {
                "trust, protocol, byte payload schema and other WIT types"
            } else {
                "protocol and WIT interfaces"
            },
        )
    } else {
        "sha256: matches pin\nscope: byte digest only; the artifact was not loaded or executed, \
         and its authenticity, identity, protocol and Component validity are not checked\n"
            .to_owned()
    };
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(format!("{declarations}{report}").as_bytes())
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
