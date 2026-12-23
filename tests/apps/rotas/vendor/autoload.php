<?php

declare(strict_types=1);

// Como o illuminate/support: só declara data_get() se o nome estiver livre neste momento.
define('DATA_GET_LIVRE', !function_exists('data_get'));
