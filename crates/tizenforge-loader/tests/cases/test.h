#pragma once
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stddef.h>
#include <sys/types.h>

#define CHECK(what) check(__FILE_NAME__, __LINE__, #what, (what))
#define CALL(handle, name) (((int (*)(void))symbol(handle, name))())

void check(const char *file, int line, const char *what, int good);
int absent(void);
// Gives absent() for a symbol or a library that does not exist.
void *symbol(void *handle, const char *name);
void *load(const char *name);
void child_path(char *path, size_t size, const char *name);
// Reads the text of the child and gives its exit status.
int finish(pid_t pid, int from, char *text, size_t size);
// Gives the exit status of the program, or the negative error number.
int output(char **argv, char **envp, char *text, size_t size);
