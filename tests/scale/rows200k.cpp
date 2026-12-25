#include <cstdio>

// More than 200,000 displayed steps over 10,000 visible values.
int v[10000];

int main() {
  int n = 0;
  for (int i = 0; i < 150000; i++) {
    v[i % 10000] = i;
    n = n + 1;
  }
  printf("%d\n", n);
}
