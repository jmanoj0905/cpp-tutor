#include <cstdlib>
long walk(int *cursor, int depth, long first_long_argument, long second_long_argument) {
  if (depth == 0) return *cursor;
  return walk(cursor, depth - 1, first_long_argument, second_long_argument) + 1;
}
void halt(int n) {
  if (n == 0) std::exit(0);
  halt(n - 1);
}
int main() {
  int x = 7;
  long r = walk(&x, 2, 1234567890L, 987654321L);
  if (r == 9) halt(1);
  return 1;
}
