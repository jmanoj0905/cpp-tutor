#include <stack>
#include <queue>
int main() {
  std::stack<int> st; st.push(1); st.push(2); st.push(3);
  std::queue<int> q; q.push(10); q.push(20);
  std::priority_queue<int> pq; pq.push(5); pq.push(9); pq.push(1);
  return st.top() + q.front() + pq.top();
}
