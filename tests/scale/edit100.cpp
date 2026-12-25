#include <algorithm>
#include <cstdio>

// Edit distance of two 100-character strings.
char s[101];
char t[101];
int dp[101][101];

int main() {
  unsigned x = 7;
  for (int i = 0; i < 100; i++) {
    x = x * 1103515245u + 12345u;
    s[i] = 'a' + (x >> 16) % 4;
    x = x * 1103515245u + 12345u;
    t[i] = (x >> 16) % 3 ? s[i] : 'a' + (x >> 20) % 4;
  }
  for (int i = 0; i <= 100; i++) {
    dp[i][0] = i;
    dp[0][i] = i;
  }
  for (int i = 1; i <= 100; i++) {
    for (int j = 1; j <= 100; j++) {
      if (s[i - 1] == t[j - 1]) {
        dp[i][j] = dp[i - 1][j - 1];
      } else {
        dp[i][j] = 1 + std::min(dp[i - 1][j - 1], std::min(dp[i - 1][j], dp[i][j - 1]));
      }
    }
  }
  printf("%d\n", dp[100][100]);
}
