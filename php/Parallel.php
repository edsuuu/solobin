<?php

declare(strict_types=1);

namespace Canivete;

use Closure;
use Laravel\SerializableClosure\SerializableClosure;
use Laravel\SerializableClosure\Support\ReflectionClosure;
use Laravel\SerializableClosure\UnsignedSerializableClosure;
use PhpToken;
use ReflectionFunction;
use ReflectionMethod;
use ReflectionReference;
use RuntimeException;
use Throwable;

/**
 * Em um worker de fundo, passa a `true` quando o servidor está encerrando.
 */
function stopping(): bool
{
    return canivete_stopping();
}

/**
 * A tarefa ou o retorno dela não pode ir para outra thread.
 */
final class ParallelError extends RuntimeException
{
}

/**
 * A tarefa morreu, ou lançou uma exceção que não pôde ser copiada.
 */
final class TaskFailed extends RuntimeException
{
}

final class TaskTimeout extends RuntimeException
{
}

final class Parallel
{
    /** @var array<string, bool> `arquivo:linha` de cada função já conferida e se ela usa $this */
    private static array $checked = [];

    /**
     * @throws Throwable
     */
    public static function run(array $tasks): array
    {
        // Uma tarefa que esperasse por outra poderia ocupar a última thread livre.
        if (defined('Canivete\IN_TASK')) {
            return array_map(self::call(...), $tasks);
        }

        $payloads = [];
        foreach ($tasks as $key => $task) {
            $payloads[] = self::pack($key, $task);
        }
        $replies = canivete_parallel($payloads);

        $results = [];
        foreach (array_keys($tasks) as $index => $key) {
            $results[$key] = self::unpack($key, $replies[$index]);
        }

        return $results;
    }

    /**
     * O lado da thread de tarefa: recebe o que pack() fez e devolve o que unpack() lê.
     */
    public static function execute(string $payload): string
    {
        try {
            $task = unserialize($payload);
            $result = self::call($task instanceof UnsignedSerializableClosure ? $task->getClosure() : $task);
            self::inspect($result, 'o retorno da tarefa');
            try {
                return serialize([true, $result]);
            } catch (Throwable $exception) {
                $message = 'o retorno da tarefa não cruza threads: ' . $exception->getMessage();
                throw new ParallelError($message, 0, $exception);
            }
        } catch (Throwable $exception) {
            return serialize([false, $exception::class, $exception->getMessage(), self::copy($exception)]);
        }
    }

    private static function call(Closure|array $task): mixed
    {
        if ($task instanceof Closure) {
            return $task();
        }

        [$class, $method] = $task;
        $target = (new ReflectionMethod($class, $method))->isStatic() ? $class : new $class();

        return [$target, $method](...array_slice($task, 2));
    }

    /**
     * @throws ParallelError
     */
    private static function pack(int|string $key, mixed $task): string
    {
        $values = [];
        if ($task instanceof Closure) {
            foreach (self::captures($task) as $name => $value) {
                $values['$' . $name] = $value;
            }
        } elseif (self::isMethod($task)) {
            foreach (array_slice($task, 2) as $index => $value) {
                $values["o argumento $index"] = $value;
            }
        } else {
            throw new ParallelError(
                "A tarefa $key não é uma função nem [Classe::class, 'metodo', ...args] de um método que existe",
            );
        }

        foreach ($values as $name => $value) {
            self::inspect($value, "A tarefa $key usa $name, e $name");
        }

        try {
            return serialize($task instanceof Closure ? SerializableClosure::unsigned($task) : $task);
        } catch (Throwable $exception) {
            $culprit = array_find_key($values, static fn (mixed $value): bool => !self::travels($value));
            $what = is_null($culprit) ? "A tarefa $key" : "A tarefa $key usa $culprit, e $culprit";

            throw new ParallelError("$what não cruza threads: " . $exception->getMessage(), 0, $exception);
        }
    }

    /**
     * @throws Throwable
     */
    private static function unpack(int|string $key, string|int $reply): mixed
    {
        if (is_int($reply)) {
            throw match ($reply) {
                1 => new TaskTimeout("A tarefa $key passou do prazo do pedido"),
                2 => new TaskFailed("A tarefa $key não rodou: todas as threads de tarefa estão presas"),
                default => new TaskFailed("A tarefa $key terminou com exit ou erro fatal; o motivo está no log"),
            };
        }

        $reply = unserialize($reply);
        if ($reply[0]) {
            return $reply[1];
        }
        [, $class, $message, $copy] = $reply;
        $exception = is_null($copy) ? null : unserialize($copy);

        throw $exception instanceof Throwable ? $exception : new TaskFailed("$class: $message");
    }

    private static function isMethod(mixed $task): bool
    {
        return is_array($task)
            && is_string($task[0] ?? null)
            && is_string($task[1] ?? null)
            && method_exists($task[0], $task[1]);
    }

    private static function copy(Throwable $exception): ?string
    {
        try {
            self::inspect($exception, 'a exceção');

            return serialize($exception);
        } catch (Throwable) {
            return null;
        }
    }

    private static function travels(mixed $value): bool
    {
        $probe = static function () use ($value): void {
        };
        try {
            serialize(SerializableClosure::unsigned($probe));

            return true;
        } catch (Throwable) {
            return false;
        }
    }

    /**
     * serialize() troca um recurso por zero sem avisar, e uma closure guardada passa pela mesma
     * conferência da tarefa. Quem tem __serialize() ou __sleep() pode deixar um recurso para trás,
     * mas não uma closure: a biblioteca entra em todas as propriedades, e a classe pode serializá-la
     * por conta própria.
     *
     * @param bool $sent se $value vai na cópia ou só está em uma propriedade do objeto
     * @param array<int, array<int|string, mixed>> $seen o que já foi visitado; guardar o valor impede
     *     que o PHP dê o mesmo id a outro objeto
     * @throws ParallelError
     */
    private static function inspect(mixed $value, string $what, bool $sent = true, array &$seen = []): void
    {
        if (is_scalar($value) || is_null($value)) {
            return;
        }
        if ($value instanceof SerializableClosure || $value instanceof UnsignedSerializableClosure) {
            $value = $value->getClosure();
        }
        if (is_object($value)) {
            $id = spl_object_id($value);
            if (isset($seen[(int) $sent][$id])) {
                return;
            }
            $seen[(int) $sent][$id] = $value;
            if ($value instanceof Closure) {
                $value = self::captures($value);
            } elseif ($sent && (method_exists($value, '__serialize') || method_exists($value, '__sleep'))) {
                self::inspect((array) $value, $what, false, $seen);
                $value = self::chosen($value, $what);
            } else {
                $value = (array) $value;
            }
        }
        if (!is_array($value)) {
            if (!$sent) {
                return;
            }
            throw new ParallelError("$what guarda um recurso (arquivo ou conexão aberta), que não cruza threads");
        }

        foreach ($value as $key => $item) {
            if (is_scalar($item) || is_null($item)) {
                continue;
            }
            $reference = ReflectionReference::fromArrayElement($value, $key)?->getId();
            if (!is_null($reference) && isset($seen[(int) $sent][$reference])) {
                continue;
            }
            if (!is_null($reference)) {
                $seen[(int) $sent][$reference] = $value;
            }
            self::inspect($item, $what, $sent, $seen);
        }
    }

    /**
     * O que a classe escolheu serializar.
     *
     * @throws ParallelError
     */
    private static function chosen(object $object, string $what): array
    {
        try {
            if (method_exists($object, '__serialize')) {
                return $object->__serialize();
            }

            $names = [];
            foreach ($object->__sleep() as $name) {
                array_push($names, $name, "\0*\0$name", "\0" . $object::class . "\0$name");
            }

            return array_intersect_key((array) $object, array_flip($names));
        } catch (Throwable $exception) {
            throw new ParallelError("$what não cruza threads: " . $exception->getMessage(), 0, $exception);
        }
    }

    /**
     * O que vai junto com a closure, depois de conferir que a biblioteca consegue achá-la.
     *
     * @return array<string, mixed>
     * @throws ParallelError
     */
    private static function captures(Closure $closure): array
    {
        $reflection = new ReflectionFunction($closure);
        $place = $reflection->getFileName() . ':' . $reflection->getStartLine();
        self::$checked[$place] ??= self::usesThis($reflection, $closure, $place);

        $captures = $reflection->getClosureUsedVariables();
        if (self::$checked[$place]) {
            $captures['this'] = $reflection->getClosureThis();
        }

        return $captures;
    }

    /**
     * A biblioteca acha a closure pela linha. Com outra função na linha em que ela começa ou termina,
     * serializa uma no lugar da outra, sem erro.
     *
     * ponytail: também recusa a função que termina na linha em que uma função de dentro dela começa.
     * Distinguir as duas exige seguir os parênteses; pôr o fim em outra linha resolve.
     *
     * @throws ParallelError
     */
    private static function usesThis(ReflectionFunction $reflection, Closure $closure, string $place): bool
    {
        if (!$reflection->isAnonymous()) {
            throw new ParallelError(
                "{$reflection->getName()}(...) não cruza threads; use [Classe::class, 'metodo', ...args]",
            );
        }
        $file = (string) $reflection->getFileName();
        if (!is_file($file)) {
            throw new ParallelError("A função de $place não vem de um arquivo (eval) e não cruza threads");
        }

        [$first, $last] = [$reflection->getStartLine(), $reflection->getEndLine()];
        $starts = [$first => 0, $last => 0];
        foreach (PhpToken::tokenize((string) file_get_contents($file)) as $token) {
            if ($token->is([T_FN, T_FUNCTION]) && isset($starts[$token->line])) {
                $starts[$token->line]++;
            }
        }
        if ($starts[$first] !== 1 || ($last !== $first && $starts[$last] > 0)) {
            $line = $starts[$first] !== 1 ? $first : $last;
            throw new ParallelError(
                "Há mais de uma função em $file:$line; ponha cada função em sua linha"
                . " ou use [Classe::class, 'metodo', ...args]",
            );
        }

        return (new ReflectionClosure($closure))->isBindingRequired();
    }
}
