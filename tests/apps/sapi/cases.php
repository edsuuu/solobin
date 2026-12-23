<?php

declare(strict_types=1);

/** As mesmas respostas para os dois modos: routes/web.php (worker) e public/index.php (clássico). */

$boot = uniqid();

return [
    '/' => fn (): string => 'ok',
    '/boot' => fn (): string => $boot,
    '/info' => fn (): array => [canivete_info(), canivete_stopping()],
    '/server' => function (): array {
        $names = [
            'REQUEST_METHOD', 'REQUEST_URI', 'QUERY_STRING', 'SERVER_PROTOCOL', 'SERVER_NAME', 'SERVER_ADDR',
            'SERVER_PORT', 'REMOTE_ADDR', 'REQUEST_SCHEME', 'CONTENT_TYPE', 'CONTENT_LENGTH', 'HTTP_X_DONO',
            'PHP_AUTH_USER', 'PHP_AUTH_PW',
        ];
        $values = array_map(fn (string $name): mixed => $_SERVER[$name] ?? null, $names);
        $values[] = filter_input(INPUT_SERVER, 'REQUEST_METHOD');
        $values[] = $_SERVER['DOCUMENT_ROOT'] === __DIR__ . '/public' && is_file($_SERVER['SCRIPT_FILENAME']);
        $values[] = $_SERVER['SCRIPT_NAME'] === $_SERVER['PHP_SELF'];
        $values[] = $_SERVER['REMOTE_PORT'] > 0 && abs($_SERVER['REQUEST_TIME'] - time()) < 5;

        return $values;
    },
    '/dados' => fn (): array => [
        $_GET, $_POST, $_COOKIE, $_REQUEST, $_FILES, $_SERVER['HTTP_X_DONO'] ?? null, file_get_contents('php://input'),
        filter_input(INPUT_GET, 'g'), filter_input(INPUT_POST, 'p'), filter_input(INPUT_COOKIE, 'c'),
        $_SERVER['PHP_AUTH_USER'] ?? null, $_SERVER['CONTENT_TYPE'] ?? null, http_response_code(),
    ],
    '/upload' => function (): array {
        $file = $_FILES['arquivo'];

        return [
            $file['name'], $file['type'], $file['error'], $file['size'], hash_file('sha256', $file['tmp_name']),
            is_uploaded_file($file['tmp_name']), $_POST, $file['tmp_name'],
        ];
    },
    '/arquivo-existe' => fn (): array => [is_file($_GET['caminho'])],
    '/cabecalhos' => function (): string {
        http_response_code(202);
        header('X-Some: 1');
        header('X-Fica: 1');
        header_remove('X-Some');
        header('Set-Cookie: a=1', false);
        setcookie('b', '2', ['httponly' => true]);

        return headers_sent() ? 'enviados' : 'pendentes';
    },
    '/redireciona' => function (): string {
        header('Location: /destino');

        return '';
    },
    '/ambiente' => fn (): array => array_map(
        fn (string $name): array => [$_ENV[$name] ?? null, $_SERVER[$name] ?? null, getenv($name)],
        ['SO_NO_ARQUIVO', 'NOS_DOIS', 'COMPOSTA'],
    ),
    '/limites' => fn (): array => [
        ini_get('post_max_size'), ini_get('upload_max_filesize'), ini_get('memory_limit'), ini_get('precision'),
    ],
    '/sessao' => function (): array {
        session_save_path(__DIR__);
        session_start();
        $_SESSION['total'] = ($_SESSION['total'] ?? 0) + 1;

        return [$_SESSION['total']];
    },
    '/sem-sessao' => fn (): array => [isset($_SESSION), session_id(), session_status() === PHP_SESSION_NONE],
    '/prazo' => function (): never {
        set_time_limit(1);
        while (true);
    },
    '/prazo-ini' => function (): never {
        ini_set('max_execution_time', '1');
        while (true);
    },
    '/prazo-dormindo' => function (): string {
        set_time_limit(1);
        sleep(2);

        return 'passou do prazo';
    },
    '/laco' => function (): never {
        while (true);
    },
    '/prazo-atual' => fn (): array => [ini_get('max_execution_time')],
    '/excecao' => fn () => throw new RuntimeException('segredo'),
    '/inexistente' => fn () => funcao_que_nao_existe(),
    '/sair' => function (): never {
        echo 'saiu';
        exit;
    },
    '/memoria' => fn (): string => str_repeat('a', 1 << 30),
    '/recursao' => function (): int {
        $recurse = function (int $depth) use (&$recurse): int {
            return $recurse($depth + 1) + 1;
        };

        return $recurse(0);
    },
    '/recursao-nativa' => function (): array {
        $recurse = function (int $depth) use (&$recurse): array {
            return array_map($recurse, [$depth + 1]);
        };

        return $recurse(0);
    },
    '/fatal-depois-da-saida' => function (): never {
        echo 'pela metade';
        flush();
        funcao_que_nao_existe();
    },
];
