#ifndef CANIVETE_SHIM_H
#define CANIVETE_SHIM_H

#include <stddef.h>

/* Marcas da máquina virtual do PHP; valem até cv_thread_detach da mesma thread. */
typedef struct {
  void *vm_interrupt, *timed_out;
} cv_thread;

/* Os textos apontados valem até a próxima chamada de cv_host_next_request ou o fim de cv_execute. */
typedef struct {
  const char *script; /* caminho absoluto */
  const char *method; /* NULL fora de um pedido HTTP */
  const char *uri, *query, *content_type, *cookie, *authorization;
  long content_length;
  const char *const *variables; /* pares nome, valor de $_SERVER */
  size_t n_variables;           /* número de pares */
  const char *const *argv;
  int argc; /* maior que zero só na linha de comando */
} cv_request;

/* Uma tarefa de parallel(): os bytes que vão ou, depois de cv_host_parallel, os que voltaram. */
typedef struct {
  const char *data;
  size_t length;
  int failure; /* 0 = terminou; 1 = passou do prazo; 2 = sem thread livre; 3 = exit ou erro fatal */
} cv_task;

/* Uma vez por processo, antes de qualquer thread. `name` é o PHP_SAPI; `dev` aparece em canivete_info().
 * 0 = ok. */
int cv_startup(const char *name, const char *ini_entries, int dev);
cv_thread cv_thread_attach(void);
void cv_thread_detach(void);
/* 0 a 255: código de saída do script; -1: a requisição não iniciou. Nenhum longjmp sai daqui. */
int cv_execute(const cv_request *request, void *host);
/* De qualquer thread. Quem chama garante que a thread ainda está no trabalho que venceu. */
void cv_interrupt(const cv_thread *thread);
/* Da própria thread, entre um trabalho e outro. */
void cv_clear_interrupt(void);

/* Implementados em Rust. Nunca propagam panic nem chamam o PHP de volta. */
size_t cv_host_write(void *host, const char *data, size_t length);
size_t cv_host_read_body(void *host, char *buffer, size_t length);
void cv_host_status(void *host, int status);
void cv_host_header(void *host, const char *line, size_t length);
int cv_host_next_request(void *host, cv_request *next); /* bloqueia; 0 = encerrar */
void cv_host_finish_request(void *host);
int cv_host_next_task(void *host, cv_task *next); /* bloqueia; 0 = encerrar; vale até cv_host_finish_task */
void cv_host_finish_task(void *host, const char *data, size_t length);
/* Bloqueia até todas terminarem e troca cada tarefa pela resposta, que vale até a próxima chamada ou o
 * próximo pedido. 0 = não há threads de tarefa aqui. */
int cv_host_parallel(void *host, cv_task *tasks, size_t count);
void cv_host_time_limit(void *host, long seconds); /* conta a partir de agora; 0 = sem prazo */
int cv_host_stopping(void *host);                   /* 1 = o servidor está encerrando */
void cv_host_log(const char *message);

#endif
