#include <string>
#include <vector>
#include <algorithm>
using namespace std;
// An 11×41 LCS table: its grid shrinks to the 14px floor and is wider than
// its panel, so it scrolls inside .dp-headed (and stays under the tracer's
// step cap).
int main() {
    string s1 = "bbcdaadcbb";
    string s2 = "bcaddbaaadcabccbacbaccbbcccacdbbbdcacacc";
    int n = s1.size(), m = s2.size();
    vector<vector<int>> dp(n + 1, vector<int>(m + 1, 0));
    for (int i = 1; i <= n; i++) {
        for (int j = 1; j <= m; j++) {
            if (s1[i - 1] == s2[j - 1]) {
                dp[i][j] = 1 + dp[i - 1][j - 1];
            } else {
                dp[i][j] = max(dp[i - 1][j], dp[i][j - 1]);
            }
        }
    }
    return dp[n][m] > 0 ? 0 : 1;
}
