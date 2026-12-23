/* SAPI "canivete". Todo zend_try mora neste arquivo: nenhum longjmp do PHP atravessa Rust. */
#include <php.h>
#include <SAPI.h>
#include <TSRM.h>
#include <ext/session/php_session.h>
#include <ext/standard/url_scanner_ex.h>
#include <php_ini.h>
#include <php_main.h>
#include <php_output.h>
#include <php_variables.h>
#include <rfc1867.h>
#include <zend_call_stack.h>
#include <zend_signal.h>
#include <zend_stream.h>

#include "shim.h"

static __thread cv_request current;
static int development;

static size_t cv_ub_write(const char *data, size_t length) {
  size_t written = cv_host_write(SG(server_context), data, length);
  if (written < length) {
    php_handle_aborted_connection();
  }
  return written;
}

static size_t cv_read_post(char *buffer, size_t length) {
  return cv_host_read_body(SG(server_context), buffer, length);
}

static char *cv_read_cookies(void) { return (char *)current.cookie; }

static int cv_send_headers(sapi_headers_struct *headers) {
  cv_host_status(SG(server_context), headers->http_response_code);
  zend_llist_position position;
  sapi_header_struct *header = zend_llist_get_first_ex(&headers->headers, &position);
  for (; header; header = zend_llist_get_next_ex(&headers->headers, &position)) {
    cv_host_header(SG(server_context), header->header, header->header_len);
  }
  return SAPI_HEADER_SENT_SUCCESSFULLY;
}

/* Com o filtro no caminho, filter_input(INPUT_SERVER, ...) também enxerga o valor. */
static void register_variable(const char *name, const char *value, zval *server) {
  char *text = (char *)value;
  size_t length = strlen(value);
  if (sapi_module.input_filter(PARSE_SERVER, name, &text, length, &length)) {
    php_register_variable_safe(name, text, length, server);
  }
}

static void cv_register_variables(zval *server) {
  php_import_environment_variables(server);
  for (size_t index = 0; index < current.n_variables; index++) {
    register_variable(current.variables[index * 2], current.variables[index * 2 + 1], server);
  }
}

static void cv_log_message(const char *message, int type) { cv_host_log(message); }

static void load_request(const cv_request *request) {
  current = *request;
  SG(request_info).request_method = current.method;
  SG(request_info).request_uri = (char *)current.uri;
  SG(request_info).query_string = (char *)current.query;
  SG(request_info).content_type = current.content_type;
  SG(request_info).content_length = current.content_length;
  SG(request_info).path_translated = (char *)current.script;
  SG(request_info).argc = current.argc;
  SG(request_info).argv = (char **)current.argv;
  SG(sapi_headers).http_response_code = 200;
  php_handle_auth_data(current.authorization);
}

/* No lugar do alarme do PHP, que é um sinal do processo inteiro: set_time_limit, ini_set e a
 * configuração informam o prazo ao host. EG(timeout_seconds) aparece na mensagem de erro e só pode
 * ser diferente de zero com o script em execução, porque php_request_startup armaria o alarme com ele. */
static ZEND_INI_MH(on_time_limit) {
  EG(timeout_seconds) = 0;
  if (stage == ZEND_INI_STAGE_RUNTIME && SG(server_context)) {
    EG(timeout_seconds) = ZEND_ATOL(ZSTR_VAL(new_value));
    cv_host_time_limit(SG(server_context), EG(timeout_seconds));
  }
  return SUCCESS;
}

/* Qualquer outro valor também armaria o alarme. O corpo já chegou inteiro quando o PHP começa. */
static ZEND_INI_MH(on_input_time) {
  PG(max_input_time) = -1;
  return SUCCESS;
}

static void start_time_limit(void) {
  EG(timeout_seconds) = INI_INT("max_execution_time");
  cv_host_time_limit(SG(server_context), EG(timeout_seconds));
}

/* O prazo que um pedido mudou não vale para o seguinte. */
static void restore_time_limit(void) {
  zend_string *name = ZSTR_INIT_LITERAL("max_execution_time", 0);
  zend_restore_ini_entry(name, ZEND_INI_STAGE_RUNTIME);
  zend_string_release(name);
}

/* Fecha php://input que a aplicação deixou aberto: ele aponta para o corpo, liberado logo depois. */
static void close_input_streams(void) {
  zend_resource *resource;
  ZEND_HASH_FOREACH_PTR(&EG(regular_list), resource) {
    if (resource->type != php_file_le_stream()) {
      continue;
    }
    php_stream *stream = resource->ptr;
    if (stream && strcmp(stream->ops->label, "Input") == 0) {
      zend_list_close(resource); /* a variável do PHP ainda é dona da referência */
    }
  }
  ZEND_HASH_FOREACH_END();
}

/* Grava e solta a sessão. Portado de frankenphp_reset_session_state, do FrankenPHP 1.14.2
 * (MIT, Kévin Dunglas; ver licenses/frankenphp.txt). Os tratadores que a aplicação registrou ao subir
 * ficam; o RSHUTDOWN da extensão os apagaria. */
static void close_session(void) {
  if (PS(id)) {
    zval *constant = zend_get_constant_str(ZEND_STRL("SID"));
    if (constant) { /* esvaziada, não apagada: o cache do script pode apontar para ela */
      zval_ptr_dtor(constant);
      ZVAL_EMPTY_STRING(constant);
    }
  }

  php_session_flush(1);
  zval_ptr_dtor(&PS(http_session_vars));
  ZVAL_UNDEF(&PS(http_session_vars));
  if (PS(mod_data) || PS(mod_user_implemented)) {
    PS(mod)->s_close(&PS(mod_data));
  }
  if (PS(id)) {
    zend_string_release(PS(id));
    PS(id) = NULL;
  }
  if (PS(session_vars)) {
    zend_string_release(PS(session_vars));
    PS(session_vars) = NULL;
  }
  if (PS(session_started_filename)) {
    zend_string_release(PS(session_started_filename));
    PS(session_started_filename) = NULL;
    PS(session_started_lineno) = 0;
  }
  PS(session_status) = php_session_none;
  PS(in_save_handler) = 0;
  PS(set_handler) = 0;
  PS(mod_data) = NULL;
  PS(mod_user_is_open) = 0;
  PS(define_sid) = 1;
}

/* Encerra saída, cabeçalhos, corpo, sessão e superglobais do pedido anterior sem encerrar o script do
 * worker. A ordem segue frankenphp_worker_request_shutdown, do FrankenPHP 1.14.2. */
static void end_request(void) {
  php_output_end_all();
  close_session();
  php_output_deactivate();
  PHP_RSHUTDOWN(url_scanner_ex)(0, 0);

  zend_module_entry *filter = zend_hash_str_find_ptr(&module_registry, ZEND_STRL("filter"));
  if (filter) { /* as cópias que filter_input lê */
    filter->request_shutdown_func(filter->type, filter->module_number);
  }

  php_stream *body = SG(request_info).request_body;
  close_input_streams();
  sapi_deactivate();
  if (body) {
    zend_list_delete(body->res);
  }

  for (int index = 0; index < NUM_TRACK_VARS; index++) {
    zval_ptr_dtor_nogc(&PG(http_globals)[index]);
    ZVAL_UNDEF(&PG(http_globals)[index]);
  }
  zend_hash_str_del(&EG(symbol_table), ZEND_STRL("_SESSION"));
  restore_time_limit();
}

/* O tratador de erros da aplicação não vê os avisos de formulário malformado: ela ainda não tem pedido. */
static void begin_request(const cv_request *request) {
  zval user_handler;
  ZVAL_COPY_VALUE(&user_handler, &EG(user_error_handler));
  ZVAL_UNDEF(&EG(user_error_handler));

  load_request(request);
  PG(header_is_being_sent) = 0;
  PG(connection_status) = PHP_CONNECTION_NORMAL;
  php_output_activate();
  sapi_activate();
  if (PG(output_buffering)) {
    php_output_start_user(NULL, PG(output_buffering) > 1 ? PG(output_buffering) : 0, PHP_OUTPUT_HANDLER_STDFLAGS);
  }
  php_hash_environment();

  ZVAL_COPY_VALUE(&EG(user_error_handler), &user_handler);
}

ZEND_BEGIN_ARG_WITH_RETURN_TYPE_INFO_EX(arginfo_canivete_handle_request, 0, 1, _IS_BOOL, 0)
ZEND_ARG_TYPE_INFO(0, handler, IS_CALLABLE, 0)
ZEND_END_ARG_INFO()

/* Atende um pedido. Exceção, exit ou erro fatal no handler encerra o script do worker sem
 * cv_host_finish_request: é assim que o host sabe que o pedido falhou. */
static PHP_FUNCTION(canivete_handle_request) {
  zend_fcall_info call;
  zend_fcall_info_cache cache;
  ZEND_PARSE_PARAMETERS_START(1, 1)
  Z_PARAM_FUNC(call, cache)
  ZEND_PARSE_PARAMETERS_END();

  void *host = SG(server_context);
  cv_request next = {0};

  end_request();
  if (EG(exception)) {
    RETURN_THROWS();
  }
  int received = cv_host_next_request(host, &next);
  cv_clear_interrupt();
  begin_request(&next);
  if (!received) {
    RETURN_FALSE;
  }
  start_time_limit();

  zval result;
  ZVAL_UNDEF(&result);
  call.retval = &result;
  zend_call_function(&call, &cache);
  zval_ptr_dtor(&result);
  if (EG(exception)) {
    RETURN_THROWS();
  }

  /* Tudo que o cliente pode notar termina antes da resposta: com a sessão ainda travada, o pedido
   * seguinte dele esperaria este worker, que pode ficar parado. */
  php_output_end_all();
  sapi_send_headers();
  close_session();
  if (SG(rfc1867_uploaded_files)) {
    destroy_uploaded_files_hash();
  }
  if (EG(exception)) {
    RETURN_THROWS();
  }
  cv_host_finish_request(host);
  cv_clear_interrupt();
  RETURN_TRUE;
}

ZEND_BEGIN_ARG_WITH_RETURN_TYPE_INFO_EX(arginfo_canivete_handle_task, 0, 1, _IS_BOOL, 0)
ZEND_ARG_TYPE_INFO(0, handler, IS_CALLABLE, 0)
ZEND_END_ARG_INFO()

/* Roda uma tarefa de parallel(). O handler recebe e devolve texto; como em canivete_handle_request, o que
 * não chega a cv_host_finish_task conta como falha. */
static PHP_FUNCTION(canivete_handle_task) {
  zend_fcall_info call;
  zend_fcall_info_cache cache;
  ZEND_PARSE_PARAMETERS_START(1, 1)
  Z_PARAM_FUNC(call, cache)
  ZEND_PARSE_PARAMETERS_END();

  void *host = SG(server_context);
  cv_task task;

  restore_time_limit();
  int received = cv_host_next_task(host, &task);
  cv_clear_interrupt();
  if (!received) {
    RETURN_FALSE;
  }
  start_time_limit();

  zval payload, result;
  ZVAL_STRINGL(&payload, task.data, task.length);
  ZVAL_UNDEF(&result);
  call.params = &payload;
  call.param_count = 1;
  call.retval = &result;
  zend_call_function(&call, &cache);
  zval_ptr_dtor(&payload);
  if (!EG(exception) && Z_TYPE(result) == IS_STRING) {
    cv_host_finish_task(host, Z_STRVAL(result), Z_STRLEN(result));
    cv_clear_interrupt();
  }
  zval_ptr_dtor(&result);
  if (EG(exception)) {
    RETURN_THROWS();
  }
  RETURN_TRUE;
}

ZEND_BEGIN_ARG_WITH_RETURN_TYPE_INFO_EX(arginfo_canivete_parallel, 0, 1, IS_ARRAY, 0)
ZEND_ARG_TYPE_INFO(0, payloads, IS_ARRAY, 0)
ZEND_END_ARG_INFO()

/* Uma lista na mesma ordem: texto da resposta ou, na falha, o número de cv_task.failure. */
static PHP_FUNCTION(canivete_parallel) {
  HashTable *payloads;
  ZEND_PARSE_PARAMETERS_START(1, 1)
  Z_PARAM_ARRAY_HT(payloads)
  ZEND_PARSE_PARAMETERS_END();

  size_t count = 0;
  cv_task *tasks = safe_emalloc(zend_hash_num_elements(payloads), sizeof(cv_task), 0);
  zval *payload;
  ZEND_HASH_FOREACH_VAL(payloads, payload) {
    if (Z_TYPE_P(payload) != IS_STRING) {
      efree(tasks);
      zend_argument_type_error(1, "must contain only strings");
      RETURN_THROWS();
    }
    tasks[count++] = (cv_task){.data = Z_STRVAL_P(payload), .length = Z_STRLEN_P(payload)};
  }
  ZEND_HASH_FOREACH_END();

  if (!cv_host_parallel(SG(server_context), tasks, count)) {
    efree(tasks);
    zend_throw_error(NULL, "parallel() só funciona em uma rota ou em um worker de fundo do modo worker");
    RETURN_THROWS();
  }
  array_init_size(return_value, count);
  for (size_t index = 0; index < count; index++) {
    if (tasks[index].failure) {
      add_next_index_long(return_value, tasks[index].failure);
    } else {
      add_next_index_stringl(return_value, tasks[index].data, tasks[index].length);
    }
  }
  efree(tasks);
}

ZEND_BEGIN_ARG_WITH_RETURN_TYPE_INFO_EX(arginfo_canivete_stopping, 0, 0, _IS_BOOL, 0)
ZEND_END_ARG_INFO()

static PHP_FUNCTION(canivete_stopping) {
  ZEND_PARSE_PARAMETERS_NONE();
  RETURN_BOOL(cv_host_stopping(SG(server_context)));
}

ZEND_BEGIN_ARG_WITH_RETURN_TYPE_INFO_EX(arginfo_canivete_info, 0, 0, IS_ARRAY, 0)
ZEND_END_ARG_INFO()

static PHP_FUNCTION(canivete_info) {
  ZEND_PARSE_PARAMETERS_NONE();
  array_init(return_value);
  add_assoc_string(return_value, "version", CANIVETE_VERSION);
  add_assoc_bool(return_value, "dev", development);
}

static const zend_function_entry cv_functions[] = {
  PHP_FE(canivete_handle_request, arginfo_canivete_handle_request)
  PHP_FE(canivete_handle_task, arginfo_canivete_handle_task)
  PHP_FE(canivete_parallel, arginfo_canivete_parallel)
  PHP_FE(canivete_stopping, arginfo_canivete_stopping)
  PHP_FE(canivete_info, arginfo_canivete_info)
  PHP_FE_END
};

static void replace_ini_handler(const char *name, ZEND_INI_MH((*handler))) {
  zend_ini_entry *entry = zend_hash_str_find_ptr(EG(ini_directives), name, strlen(name));
  entry->on_modify = handler;
}

/* Só aqui EG(ini_directives) é a tabela de onde cada thread copia a sua. */
static PHP_MINIT_FUNCTION(canivete) {
  replace_ini_handler("max_execution_time", on_time_limit);
  replace_ini_handler("max_input_time", on_input_time);
  return SUCCESS;
}

static zend_module_entry cv_module = {
  STANDARD_MODULE_HEADER, "canivete", cv_functions, PHP_MINIT(canivete), NULL, NULL, NULL, NULL,
  CANIVETE_VERSION, STANDARD_MODULE_PROPERTIES
};

static int cv_sapi_startup(sapi_module_struct *module) { return php_module_startup(module, &cv_module); }

static sapi_module_struct cv_sapi = {
  .pretty_name = "Canivete",
  .startup = cv_sapi_startup,
  .shutdown = php_module_shutdown_wrapper,
  .ub_write = cv_ub_write,
  .send_headers = cv_send_headers,
  .read_post = cv_read_post,
  .read_cookies = cv_read_cookies,
  .register_server_variables = cv_register_variables,
  .log_message = cv_log_message,
  .sapi_error = php_error, /* o PHP chama sem conferir: cabeçalho com quebra de linha, multipart hostil */
  .php_ini_ignore = 1,
  .php_ini_ignore_cwd = 1,
};

int cv_startup(const char *name, const char *ini_entries, int dev) {
  development = dev;
  cv_sapi.name = (char *)name;
  cv_sapi.phpinfo_as_text = strcmp(name, "cli") == 0;
  php_tsrm_startup();
  zend_signal_startup();
  sapi_startup(&cv_sapi); /* zera ini_entries */
  cv_sapi.ini_entries = ini_entries;
  return cv_sapi.startup(&cv_sapi) == SUCCESS ? 0 : -1;
}

/* Sem reset, o PHP não troca os tratadores de sinal do processo, que pertencem ao Rust.
 * O limite de pilha só é medido na thread que subiu o PHP; sem isto a recursão derruba o processo. */
cv_thread cv_thread_attach(void) {
  (void)ts_resource(0);
#ifdef ZEND_SIGNALS
  SIGG(reset) = 0;
#endif
#ifdef ZEND_CHECK_STACK_LIMIT
  zend_call_stack_init();
#endif
  return (cv_thread){.vm_interrupt = &EG(vm_interrupt), .timed_out = &EG(timed_out)};
}

void cv_thread_detach(void) { ts_free_thread(); }

void cv_interrupt(const cv_thread *thread) {
  zend_atomic_bool_store_ex(thread->timed_out, true);
  zend_atomic_bool_store_ex(thread->vm_interrupt, true);
}

void cv_clear_interrupt(void) {
  zend_atomic_bool_store_ex(&EG(timed_out), false);
  zend_atomic_bool_store_ex(&EG(vm_interrupt), false);
}

/* STDIN, STDOUT e STDERR, que só existem na linha de comando. */
static void register_stream(const char *name, const char *path, const char *mode) {
  php_stream *stream = php_stream_open_wrapper_ex(path, mode, 0, NULL, NULL);
  if (!stream) {
    return;
  }
  stream->flags |= PHP_STREAM_FLAG_NO_RSCR_DTOR_CLOSE;

  zend_constant constant = {0};
  php_stream_to_zval(stream, &constant.value);
  Z_CONSTANT_FLAGS(constant.value) = 0;
  constant.name = zend_string_init_interned(name, strlen(name), 0);
  zend_register_constant(&constant);
}

static void execute_script(const cv_request *request) {
  zend_file_handle file;
  zend_stream_init_filename(&file, request->script);
  file.primary_script = 1;
  CG(skip_shebang) = 1;
  EG(exit_status) = 0;
  zend_first_try {
    if (request->argc > 0) {
      register_stream("STDIN", "php://stdin", "rb");
      register_stream("STDOUT", "php://stdout", "wb");
      register_stream("STDERR", "php://stderr", "wb");
    }
    start_time_limit();
    php_execute_script(&file);
  }
  zend_end_try();
  zend_destroy_file_handle(&file);
}

int cv_execute(const cv_request *request, void *host) {
  SG(server_context) = host;
  if (request->method) { /* modo clássico: roda na pasta do script, como no FPM */
    SG(options) &= ~SAPI_OPTION_NO_CHDIR;
  } else {
    SG(options) |= SAPI_OPTION_NO_CHDIR;
  }
  EG(timeout_seconds) = 0;
  load_request(request);

  int started = php_request_startup() == SUCCESS;
  if (started) {
    execute_script(request);
  }
  php_request_shutdown(NULL); /* também depois de um início que falhou, como no Apache */

  SG(server_context) = NULL;
  return started ? EG(exit_status) & 0xff : -1; /* uma função de encerramento pode mudar o código */
}
