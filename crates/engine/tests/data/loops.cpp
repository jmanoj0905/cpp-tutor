#include <cstdio>
#include <string>
#include <vector>
using namespace std;

int total(vector<int>& a) {
    int sum = 0;
    for (int i = 1; i < 3; i++) {
        sum += a[i];
        puts("INDEX");
    }
    for (auto i : a) {
        sum += i;
        puts("VALUE");
    }
    return sum;
}

void look(vector<vector<int>>& board) {
    for (int i = 0; i < 1; i++) {
        for (int j = 0; j < 2; j++) {
            int nextR = i + 1;
            int nextC = j;
            if (board[nextR][nextC] == 1) puts("NEAR");
        }
    }
}

int main() {
    for (int round = 0; round < 2; round++) {
        puts("ROUND");
        for (int at = 0; at < 2; at++) {
            puts("AT");
        }
        int late = round + 5;
        printf("%d\n", late);
    }
    vector<int> a = {1, 2, 0};
    total(a);
    vector<vector<int>> board = {{0, 0}, {0, 1}};
    look(board);
    vector<string> rank[2];
    rank[0].push_back("x");
    puts("RANK");
}
