<?php

declare(strict_types=1);

namespace App;

use PDO;

final class Notes
{
    /** @return array<int, string> as 20 mais novas primeiro */
    public static function all(): array
    {
        return self::database()->query('SELECT text FROM notes ORDER BY id DESC LIMIT 20')->fetchAll(PDO::FETCH_COLUMN);
    }

    public static function add(string $text): void
    {
        self::database()->prepare('INSERT INTO notes (text) VALUES (?)')->execute([$text]);
    }

    private static function database(): PDO
    {
        $folder = storage_path();
        if (!is_dir($folder)) {
            mkdir($folder, 0700, true);
        }
        $database = new PDO('sqlite:' . $folder . '/demo.sqlite');
        $database->exec('CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY, text TEXT NOT NULL)');

        return $database;
    }
}
