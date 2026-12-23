//! `parallel()`: tempo, ordem, falhas e a regra de uma função por linha.

mod comum;

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use comum::{Server, TempFolder, app, canivete, get, port};

const PORT: u16 = 4236;

fn serve(folder: &TempFolder) -> Server {
    Server::start(&canivete(), folder.path(), &["serve"], port(PORT)).unwrap()
}

fn start(config: &str) -> (Server, TempFolder) {
    let folder = app("paralelo", config);

    (serve(&folder), folder)
}

fn milliseconds(server: &mut Server, tasks: usize) -> u32 {
    let text = server.get(&format!("/cpu/{tasks}")).text();
    let rest = text.strip_prefix(r#"{"ms":"#).unwrap_or_else(|| panic!("{text}"));

    rest.split(',').next().unwrap().parse().unwrap()
}

#[test]
fn four_cpu_tasks_take_less_than_twice_the_time_of_one() {
    let (mut server, _folder) = start("[server]\nworkers = 1\n[tasks]\nthreads = 4\n");
    milliseconds(&mut server, 4); // as threads nascem aqui

    // A máquina é dividida: vale a melhor de cinco medições, cada uma com as duas partes juntas.
    let mut seen = Vec::new();
    for _ in 0..5 {
        let (one, four) = (milliseconds(&mut server, 1), milliseconds(&mut server, 4));
        seen.push((one, four));
        if four < one * 2 {
            println!("uma tarefa: {one} ms; quatro: {four} ms");
            return;
        }
    }
    panic!("(uma, quatro) em ms: {seen:?}");
}

#[test]
fn results_keep_keys_and_order() {
    let (mut server, _folder) = start("[server]\nworkers = 1\n");

    let expected = r#"{"lenta":1,"rápida":2,"7":"vendas de maio","instância":"loja centro"}"#;
    assert_eq!(server.get("/ordem").text(), expected);
    assert_eq!(server.get("/vazio").text(), "[]");
    assert_eq!(server.get("/com-this").text(), r#"["com this sul"]"#);
    assert_eq!(server.get("/sem-this").text(), r#"["sem this"]"#, "o $this que a função não usa fica");
    assert_eq!(server.get("/capturada").text(), r#"["ab"]"#);
}

/// O exemplo do `objetivo.md`: a tarefa lê o pedido de quem a chamou.
#[test]
fn tasks_read_the_captured_request() {
    let (mut server, _folder) = start("[server]\nworkers = 1\n[tasks]\nthreads = 1\n");
    let mut ask = |kind: &str, body: &str| {
        let kind = format!("Content-Type: {kind}");
        server.send("POST", "/relatorio", &[&kind], body.as_bytes()).text()
    };

    let form = "application/x-www-form-urlencoded";
    assert_eq!(ask(form, "mes=maio"), r#"{"vendas":"vendas de maio","estoque":"estoque"}"#);
    assert_eq!(ask("application/json", r#"{"mes":"junho"}"#), r#"{"vendas":"vendas de junho","estoque":"estoque"}"#);
    assert_eq!(ask(form, ""), r#"{"vendas":"vendas de ","estoque":"estoque"}"#, "nada do pedido anterior");
}

#[test]
fn tasks_have_the_environment_but_no_request() {
    let folder = app("paralelo", "[server]\nworkers = 1\n");
    fs::write(folder.path().join(".env"), "LOJA=centro\n").unwrap();

    assert_eq!(serve(&folder).get("/configuracao?a=1").text(), r#"[["centro",true,true]]"#);
}

#[test]
fn failure_in_a_task_reaches_the_caller_and_the_thread_recovers() {
    let (mut server, _folder) = start("[server]\nworkers = 1\n[tasks]\nthreads = 1\n");

    let text = server.get("/excecao").text();
    assert_eq!(text, r#"{"erro":"App\\EstoqueVazio","mensagem":"acabou o café"}"#);
    let aborted = server.get("/aborta");
    assert_eq!((aborted.status, aborted.text().as_str()), (418, "bule"));

    for (uri, class, part) in [
        ("/excecao-presa", "TaskFailed", "original"),
        ("/sair", "TaskFailed", "exit"),
        ("/memoria", "TaskFailed", "erro fatal"),
        ("/retorno-recurso", "ParallelError", "o retorno"),
        ("/retorno-recurso-em-caixa", "ParallelError", "o retorno da tarefa guarda um recurso"),
    ] {
        let text = server.get(uri).text();
        assert!(text.starts_with(&format!(r#"{{"erro":"Canivete\\{class}""#)) && text.contains(part), "{uri}: {text}");
        assert_eq!(server.get("/capturada").text(), r#"["ab"]"#, "depois de {uri}");
    }
}

#[test]
fn what_cannot_cross_threads_fails_with_the_name_of_the_variable() {
    let (mut server, _folder) = start("[server]\nworkers = 1\n");

    for (uri, part) in [
        ("/recurso", "$arquivo guarda um recurso"),
        ("/recurso-fundo", "$opcoes guarda um recurso"),
        ("/recurso-em/serialize", "$caixa guarda um recurso"),
        ("/recurso-em/sleep", "$caixa guarda um recurso"),
        ("/recurso-em/array-object", "$caixa guarda um recurso"),
        ("/recurso-em/closure", "$caixa guarda um recurso"),
        ("/recurso-em/dentro", "$caixa guarda um recurso"),
        ("/recurso-em/repetido", "$caixa guarda um recurso"),
        ("/lacrada", "$caixa não cruza threads: a caixa está lacrada"),
        ("/pdo", "$banco não cruza threads"),
        ("/eval", "eval"),
        ("/nome", "[Classe::class, 'metodo', ...args]"),
        ("/metodo-errado", "um método que existe"),
    ] {
        let text = server.get(uri).text();
        assert!(text.starts_with(r#"{"erro":"Canivete\\ParallelError""#) && text.contains(part), "{uri}: {text}");
    }
    assert_eq!(server.get("/recurso-descartado").text(), r#"["ab"]"#, "a classe deixou o recurso para trás");
}

/// Confere o valor, não só a ausência de erro: a biblioteca troca uma função pela outra calada.
#[test]
fn functions_sharing_a_line_are_refused_and_never_swapped() {
    let (mut server, _folder) = start("[server]\nworkers = 1\n");

    let wrapped = ["caixa/Caixa", "caixa/CaixaAntiga", "caixa/CaixaTexto", "embrulhada"];
    for case in ["fn", "function", "map", "fim", "metodo", "capturada"].iter().chain(&wrapped) {
        let text = server.get(&format!("/linha/{case}")).text();
        assert!(text.starts_with(r#"{"erro":"Canivete\\ParallelError""#), "{case}: {text}");
        assert!(text.contains("ponha cada função em sua linha") && text.contains(".php:"), "{case}: {text}");
    }
    for case in wrapped {
        assert_eq!(server.get(&format!("/{case}")).text(), r#"["ab"]"#, "{case}, uma por linha");
    }
    assert_eq!(server.get("/linha/map-separado").text(), "[10,20,30]");
}

#[test]
fn second_call_from_the_same_line_does_not_read_the_file_again() {
    let folder = app("paralelo", "[server]\nworkers = 1\n[php]\nini = { \"opcache.revalidate_freq\" = \"600\" }\n");
    let file = folder.path().join("tarefa.php");
    fs::write(&file, "<?php\nreturn fn () => 'primeira';\n").unwrap();
    let mut server = serve(&folder);
    assert_eq!(server.get("/de-arquivo").text(), r#"["primeira"]"#);

    // Contada de novo, a linha teria duas funções e a chamada seria recusada.
    fs::write(&file, "<?php\nreturn [fn () => 'a', fn () => 'b'][0];\n").unwrap();

    assert_eq!(server.get("/de-arquivo").text(), r#"["primeira"]"#);
}

#[test]
fn many_callers_share_two_threads_without_deadlock() {
    let (mut server, _folder) = start("[server]\nworkers = 4\n[tasks]\nthreads = 2\n");
    assert_eq!(server.get("/aninhado").text(), "[3,3]");
    let address = server.address();

    let calls: Vec<_> = (0..50)
        .map(|index| thread::spawn(move || get(address, if index % 2 == 0 { "/muitas" } else { "/aninhado" }).text()))
        .collect();
    for (index, call) in calls.into_iter().enumerate() {
        let expected = if index % 2 == 0 { "[1,2,3,4,5,6]" } else { "[3,3]" };
        assert_eq!(call.join().unwrap(), expected);
    }
}

#[test]
fn endless_task_times_out_before_the_request_and_frees_the_thread() {
    let (mut server, _folder) = start("[server]\nworkers = 1\nrequest_timeout = 2\n[tasks]\nthreads = 1\n");

    for _ in 0..2 {
        let start = Instant::now();
        let text = server.get("/laco").text();
        assert!(text.starts_with(r#"{"erro":"Canivete\\TaskTimeout""#), "{text}");
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        assert_eq!(server.get("/capturada").text(), r#"["ab"]"#);
    }

    let uncaught = server.get("/laco-sem-captura");
    assert_eq!((uncaught.status, uncaught.text().as_str()), (504, "Tempo esgotado"));
}

/// No `dev`, a classe usada pela tarefa também é relida.
#[test]
fn dev_reloads_the_code_of_the_tasks() {
    let folder = app("paralelo", "[server]\nworkers = 1\n[tasks]\nthreads = 1\n");
    let mut server = Server::start(&canivete(), folder.path(), &["dev"], port(PORT)).unwrap();
    assert!(server.get("/ordem").text().contains("vendas de maio"));

    let file = folder.path().join("app/Relatorio.php");
    let edited = fs::read_to_string(&file).unwrap().replace("vendas de", "faturamento de");
    fs::write(&file, edited).unwrap();

    assert!(server.get("/ordem").text().contains("faturamento de maio"));
}
