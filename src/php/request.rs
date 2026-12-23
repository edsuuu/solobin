//! O pedido em textos terminados em NUL, como o PHP lê.

use std::ffi::{CStr, CString, OsString, c_char, c_int, c_long};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::ptr;

use crate::Result;
use crate::pool::Job;

const SOFTWARE: &str = concat!("Canivete/", env!("CARGO_PKG_VERSION"));

/// Espelho de `cv_request` em `shim.h`.
#[repr(C)]
pub struct RawRequest {
    script: *const c_char,
    method: *const c_char,
    uri: *const c_char,
    query: *const c_char,
    content_type: *const c_char,
    cookie: *const c_char,
    authorization: *const c_char,
    content_length: c_long,
    variables: *const *const c_char,
    n_variables: usize,
    argv: *const *const c_char,
    argc: c_int,
}

/// Script que atende os pedidos e a pasta pública do projeto.
pub struct Site {
    script: CString,
    variables: Vec<(String, Vec<u8>)>,
}

impl Site {
    pub fn new(script: &Path, public: &Path) -> Result<Site> {
        let name = script.file_name().ok_or("o script não tem nome")?;
        let name = [b"/", name.as_bytes()].concat();
        let path = script.as_os_str().as_bytes();
        let variables = [
            ("SERVER_SOFTWARE", SOFTWARE.as_bytes()),
            ("DOCUMENT_ROOT", public.as_os_str().as_bytes()),
            ("SCRIPT_FILENAME", path),
            ("SCRIPT_NAME", &name),
            ("PHP_SELF", &name),
        ];

        Ok(Site {
            script: CString::new(path)?,
            variables: variables.map(|(name, value)| (name.to_owned(), value.to_owned())).into(),
        })
    }

    /// Diz ao script do runtime, em `SCRIPT_FILENAME`, qual arquivo do projeto ele deve incluir.
    pub fn including(mut self, file: &Path) -> Site {
        self.variables.push(("SCRIPT_FILENAME".to_owned(), file.as_os_str().as_bytes().to_owned()));

        self
    }
}

#[derive(Default)]
pub struct OwnedRequest {
    script: CString,
    method: Option<CString>,
    uri: Option<CString>,
    query: Option<CString>,
    content_type: Option<CString>,
    cookie: Option<CString>,
    authorization: Option<CString>,
    content_length: c_long,
    _variables: Vec<CString>,
    variable_pointers: Vec<*const c_char>,
    _argv: Vec<CString>,
    argv_pointers: Vec<*const c_char>,
}

impl OwnedRequest {
    /// Início da aplicação no modo worker, antes de qualquer pedido.
    pub fn boot(site: &Site) -> Result<OwnedRequest> {
        OwnedRequest { script: site.script.clone(), ..OwnedRequest::default() }.with_variables(site.variables.clone())
    }

    pub fn http(site: &Site, job: &Job) -> Result<OwnedRequest> {
        let find = |wanted: &str| {
            let header = job.headers.iter().find(|(name, _)| name.eq_ignore_ascii_case(wanted));
            header.map(|(_, value)| CString::new(value.as_slice())).transpose()
        };
        let mut variables = site.variables.clone();
        variables.extend(job_variables(job));

        OwnedRequest {
            script: site.script.clone(),
            method: Some(CString::new(job.method.as_str())?),
            uri: Some(CString::new(job.uri.as_str())?),
            query: Some(CString::new(query(job))?),
            content_type: find("content-type")?,
            cookie: find("cookie")?,
            authorization: find("authorization")?,
            content_length: c_long::try_from(job.body.len())?,
            ..OwnedRequest::default()
        }
        .with_variables(variables)
    }

    /// `script` é o caminho como a pessoa digitou; `$argv[0]` mostra esse texto.
    pub fn command(script: &Path, arguments: Vec<OsString>) -> Result<OwnedRequest> {
        let typed = script.as_os_str().as_bytes();
        let mut argv = vec![CString::new(typed)?];
        for argument in arguments {
            argv.push(CString::new(argument.into_vec())?);
        }
        let names = ["SCRIPT_FILENAME", "SCRIPT_NAME", "PHP_SELF", "PATH_TRANSLATED"];

        OwnedRequest {
            script: CString::new(std::path::absolute(script)?.into_os_string().into_vec())?,
            argv_pointers: argv.iter().map(|argument| argument.as_ptr()).collect(),
            _argv: argv,
            ..OwnedRequest::default()
        }
        .with_variables(names.map(|name| (name.to_owned(), typed.to_owned())).into())
    }

    fn with_variables(mut self, variables: Vec<(String, Vec<u8>)>) -> Result<OwnedRequest> {
        let mut texts = Vec::with_capacity(variables.len() * 2);
        for (name, value) in variables {
            texts.push(CString::new(name)?);
            texts.push(CString::new(value)?);
        }
        // Mover um CString não move o texto dele, então os ponteiros continuam valendo.
        self.variable_pointers = texts.iter().map(|text| text.as_ptr()).collect();
        self._variables = texts;

        Ok(self)
    }

    /// Os ponteiros valem enquanto `self` existir.
    pub fn raw(&self) -> RawRequest {
        let optional = |text: &Option<CString>| text.as_deref().map_or(ptr::null(), CStr::as_ptr);

        RawRequest {
            script: self.script.as_ptr(),
            method: optional(&self.method),
            uri: optional(&self.uri),
            query: optional(&self.query),
            content_type: optional(&self.content_type),
            cookie: optional(&self.cookie),
            authorization: optional(&self.authorization),
            content_length: self.content_length,
            variables: self.variable_pointers.as_ptr(),
            n_variables: self.variable_pointers.len() / 2,
            argv: self.argv_pointers.as_ptr(),
            argc: self.argv_pointers.len() as c_int, // o sistema já limita o número de argumentos
        }
    }
}

fn query(job: &Job) -> &str {
    job.uri.split_once('?').map_or("", |(_, query)| query)
}

fn job_variables(job: &Job) -> Vec<(String, Vec<u8>)> {
    let mut variables = Vec::new();
    let mut set = |name: &str, value: &[u8]| variables.push((name.to_owned(), value.to_owned()));
    set("GATEWAY_INTERFACE", b"CGI/1.1");
    set("REQUEST_SCHEME", b"http");
    set("SERVER_PROTOCOL", job.protocol.as_bytes());
    set("REQUEST_METHOD", job.method.as_bytes());
    set("REQUEST_URI", job.uri.as_bytes());
    set("QUERY_STRING", query(job).as_bytes());
    if let Some(local) = job.local {
        let address = local.ip().to_string();
        set("SERVER_ADDR", address.as_bytes());
        set("SERVER_NAME", address.as_bytes());
        set("SERVER_PORT", local.port().to_string().as_bytes());
    }
    if let Some(remote) = job.remote {
        set("REMOTE_ADDR", remote.ip().to_string().as_bytes());
        set("REMOTE_PORT", remote.port().to_string().as_bytes());
    }
    if !job.body.is_empty() {
        set("CONTENT_LENGTH", job.body.len().to_string().as_bytes());
    }

    for (name, value) in &job.headers {
        // `X_Dono`, `X.Dono` e `X-Dono` virariam a mesma variável (o PHP troca `.` por `_`): quem envia
        // passaria por cima do cabeçalho do proxy.
        if !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
            continue;
        }
        let name = name.to_ascii_uppercase().replace('-', "_");
        match name.as_str() {
            "HOST" => set("SERVER_NAME", without_port(value)),
            "CONTENT_TYPE" => set("CONTENT_TYPE", value),
            _ => {}
        }
        // `Proxy` viraria HTTP_PROXY (httpoxy); quem descarta é o próprio PHP, em check_http_proxy.
        set(&format!("HTTP_{name}"), value);
    }

    variables
}

fn without_port(host: &[u8]) -> &[u8] {
    match host.iter().rposition(|byte| *byte == b':') {
        Some(colon) if host[colon + 1..].iter().all(u8::is_ascii_digit) => &host[..colon],
        _ => host,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_loses_only_the_port() {
        for (host, name) in
            [("loja.test", "loja.test"), ("loja.test:80", "loja.test"), ("[::1]", "[::1]"), ("[::1]:80", "[::1]")]
        {
            assert_eq!(without_port(host.as_bytes()), name.as_bytes());
        }
    }
}
