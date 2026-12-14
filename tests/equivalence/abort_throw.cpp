// An uncaught exception from a nested call: no Memcheck error, the process
// dies of SIGABRT, and the last step carries Valgrind's "Process
// terminating" text as an exception.
#include <stdexcept>

int check(int x) {
  if (x > 2) {
    throw std::runtime_error("too big");
  }
  return x * 2;
}

int run(int n) {
  int total = 0;
  for (int i = 0; i < n; i++) {
    total += check(i);
  }
  return total;
}

int main() {
  int r = run(5);
  return r;
}
