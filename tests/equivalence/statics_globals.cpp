// Function-local statics alongside globals, shown in the right frame on
// every call. tick() is called three times in a row, not from a loop: a
// function with a static local called inside a for-loop trips a tracer
// assert (d3basics.c "aMin == (Addr)0") in the baseline too.
#include <cstdio>
int counter = 0;
static double ratio = 0.5;

int tick() {
  static int calls = 0;
  calls++;
  counter += calls;
  return calls;
}

int main() {
  static const char* label = "go";
  tick();
  tick();
  tick();
  printf("%s %d %g\n", label, counter, ratio);
  return 0;
}
