<?php

declare(strict_types=1);

use App\Caixa;
use App\CaixaAntiga;
use App\CaixaLacrada;
use App\CaixaTexto;
use App\EstoqueVazio;
use App\Relatorio;
use Canivete\Request;
use Canivete\Route;
use Laravel\SerializableClosure\SerializableClosure;

Route::post('/relatorio', function (Request $request) {
    [$vendas, $estoque] = parallel([
        fn () => Relatorio::vendas($request->input('mes')),
        fn () => Relatorio::estoque(),
    ]);

    return compact('vendas', 'estoque');
});

// O erro sai como dado, para o teste conferir a classe e a mensagem.
$caught = function (Request $request, Closure $next) {
    try {
        return $next($request);
    } catch (Throwable $exception) {
        return json(['erro' => $exception::class, 'mensagem' => $exception->getMessage()]);
    }
};

Route::get('/laco-sem-captura', fn () => parallel([
    function () {
        while (true);
    },
]));

Route::group(['middleware' => $caught], function () {
    Route::get('/cpu/{tasks}', function (int $tasks) {
        $work = function (): int {
            for ($index = 0, $sum = 0; $index < 8_000_000; $index++) {
                $sum = ($sum + $index) % 1_000_003;
            }

            return $sum;
        };
        $start = hrtime(true);
        $results = parallel(array_fill(0, $tasks, $work));

        return ['ms' => intdiv(hrtime(true) - $start, 1_000_000), 'results' => $results];
    });

    Route::get('/ordem', fn () => parallel([
        'lenta' => function () {
            usleep(150_000);

            return 1;
        },
        'rápida' => fn () => 2,
        7 => [Relatorio::class, 'vendas', 'maio'],
        'instância' => [Relatorio::class, 'daLoja', 'loja'],
    ]));
    Route::get('/vazio', fn () => parallel([]));
    Route::get('/com-this', fn () => (new Relatorio('sul'))->comThis());
    Route::get('/sem-this', fn () => (new Relatorio())->semThis(fopen('php://memory', 'r')));

    // Falhas da tarefa.
    Route::get('/excecao', fn () => parallel([
        fn () => 1,
        fn () => throw new EstoqueVazio('acabou o café'),
    ]));
    Route::get('/excecao-presa', fn () => parallel([[Relatorio::class, 'falha']]));
    Route::get('/aborta', fn () => parallel([
        fn () => abort(418, 'bule'),
    ]));
    Route::get('/sair', fn () => parallel([
        function () {
            exit;
        },
    ]));
    Route::get('/memoria', fn () => parallel([
        fn () => strlen(str_repeat('a', 1 << 30)),
    ]));
    Route::get('/retorno-recurso', fn () => parallel([
        fn () => fopen('php://memory', 'r'),
    ]));
    Route::get('/laco', fn () => parallel([
        function () {
            while (true);
        },
    ]));

    // O que não cruza threads.
    Route::get('/recurso', function () {
        $arquivo = fopen('php://memory', 'r');

        return parallel([
            fn () => stream_get_contents($arquivo),
        ]);
    });
    Route::get('/recurso-fundo', function () {
        $opcoes = ['a' => (object) ['b' => fopen('php://memory', 'r')]];
        $opcoes['ciclo'] = &$opcoes;

        return parallel([
            fn () => count($opcoes),
        ]);
    });
    Route::get('/pdo', function () {
        $nome = 'x';
        $banco = new PDO('sqlite::memory:');

        return parallel([
            fn () => $banco->query("select '$nome'")->fetchColumn(),
        ]);
    });
    Route::get('/lacrada', function () {
        $caixa = new CaixaLacrada();

        return parallel([
            fn () => $caixa::class,
        ]);
    });
    Route::get('/recurso-em/{tipo}', function (string $tipo) {
        $arquivo = fopen('php://memory', 'r');
        $caixa = match ($tipo) {
            'serialize' => new Caixa($arquivo),
            'sleep' => new CaixaAntiga($arquivo),
            'array-object' => new ArrayObject(['a' => $arquivo]),
            'closure' => SerializableClosure::unsigned(fn () => $arquivo),
            'dentro' => new Caixa(new CaixaAntiga([$arquivo])),
            // O mesmo objeto é descartado por uma caixa e levado pela outra.
            'repetido' => [new Caixa(1, $dentro = (object) ['a' => $arquivo]), $dentro],
        };

        return parallel([
            fn () => gettype($caixa),
        ]);
    });
    Route::get('/recurso-descartado', function () {
        $arquivo = fopen('php://memory', 'r');
        $caixas = [
            new Caixa(fn () => 'a', $arquivo),
            new CaixaAntiga(fn () => 'b', (object) ['a' => $arquivo]),
        ];

        return parallel([
            fn () => $caixas[0]->abrir() . $caixas[1]->abrir(),
        ]);
    });
    Route::get('/retorno-recurso-em-caixa', fn () => parallel([
        fn () => new Caixa(fopen('php://memory', 'r')),
    ]));
    Route::get('/eval', fn () => parallel([eval('return fn () => 1;')]));
    Route::get('/nome', fn () => parallel([strlen(...)]));
    Route::get('/metodo-errado', fn () => parallel([[Relatorio::class, 'naoExiste']]));

    // Uma função por linha.
    Route::get('/linha/fn', function () {
        return parallel([fn () => 'vendas', fn () => 'estoque']);
    });
    Route::get('/linha/function', function () {
        return parallel([function () { return 1; }, function () { return 2; }]);
    });
    Route::get('/linha/map', function () {
        return parallel(array_map(fn ($id) => fn () => $id * 10, [1, 2]));
    });
    Route::get('/linha/map-separado', function () {
        return parallel(array_map(
            fn ($id) =>
                fn () => $id * 10,
            [1, 2, 3],
        ));
    });
    // A segunda começa onde a primeira termina: a biblioteca trocava uma pela outra.
    Route::get('/linha/fim', function () {
        $lista = [1, 2];

        return parallel([
            fn () => array_map(
                fn ($item) => $item * 2,
                $lista,
            ), fn () => 'segunda',
        ]);
    });
    Route::get('/linha/metodo', fn () => (new Relatorio())->umaLinha());
    Route::get('/linha/capturada', function () {
        [$a, $b] = [fn () => 'a', fn () => 'b'];

        return parallel([
            fn () => $a() . $b(),
        ]);
    });
    Route::get('/linha/caixa/{classe}', function (string $classe) {
        $classe = "App\\$classe";
        [$a, $b] = [new $classe(fn () => 'a'), new $classe(fn () => 'b')];

        return parallel([
            fn () => $a->abrir() . $b->abrir(),
        ]);
    });
    Route::get('/linha/embrulhada', function () {
        [$a, $b] = [new SerializableClosure(fn () => 'a'), SerializableClosure::unsigned(fn () => 'b')];

        return parallel([
            fn () => $a() . $b(),
        ]);
    });
    Route::get('/caixa/{classe}', function (string $classe) {
        $classe = "App\\$classe";
        $a = new $classe(fn () => 'a');
        $b = new $classe(fn () => 'b');

        return parallel([
            fn () => $a->abrir() . $b->abrir(),
        ]);
    });
    Route::get('/embrulhada', function () {
        $a = new SerializableClosure(fn () => 'a');
        $b = SerializableClosure::unsigned(fn () => 'b');

        return parallel([
            fn () => $a() . $b(),
        ]);
    });
    Route::get('/capturada', function () {
        $a = fn () => 'a';
        $b = fn () => 'b';

        return parallel([
            fn () => $a() . $b(),
        ]);
    });

    Route::get('/aninhado', fn () => parallel([
        fn () => array_sum(parallel([
            fn () => 1,
            fn () => 2,
        ])),
        fn () => 3,
    ]));
    Route::get('/muitas', fn () => parallel(array_map(
        fn ($id) =>
            function () use ($id) {
                usleep(5_000);

                return $id;
            },
        range(1, 6),
    )));
    Route::get('/de-arquivo', fn () => parallel([require 'tarefa.php']));
    Route::get('/configuracao', fn () => parallel([
        fn () => [env('LOJA'), empty($_GET), empty($_POST)],
    ]));
});
