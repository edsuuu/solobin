<?php

declare(strict_types=1);

namespace App;

final class Report
{
    /** Trabalho de CPU, para ver mais de um núcleo ocupado. */
    public static function primes(int $limit): int
    {
        $found = 0;
        for ($number = 2; $number <= $limit; $number++) {
            for ($divisor = 2; $divisor * $divisor <= $number; $divisor++) {
                if ($number % $divisor === 0) {
                    continue 2;
                }
            }
            $found++;
        }

        return $found;
    }
}
