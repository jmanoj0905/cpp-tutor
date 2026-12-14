// A user callback called from libc keeps its frame and locals.
#include <cstdlib>

int cmp(const void* x, const void* y) {
  int a = *(const int*)x;
  int b = *(const int*)y;
  int d = a - b;
  return d;
}

int main() {
  int v[5] = {4, 1, 3, 5, 2};
  qsort(v, 5, sizeof(int), cmp);
  return v[0];
}
