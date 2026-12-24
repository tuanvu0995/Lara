/* Ladder step 2: threads with a mutex, a condition variable and thread-local storage. */
#include <pthread.h>
#include <stdio.h>

enum { THREADS = 8, ROUNDS = 10000 };

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t ready = PTHREAD_COND_INITIALIZER;
static int started;
static long total;
static __thread long mine;

static void *work(void *unused)
{
    (void)unused;
    pthread_mutex_lock(&lock);
    if (++started == THREADS) pthread_cond_broadcast(&ready);
    while (started < THREADS) pthread_cond_wait(&ready, &lock);
    pthread_mutex_unlock(&lock);
    for (int i = 0; i < ROUNDS; i++) {
        mine++;
        pthread_mutex_lock(&lock);
        total++;
        pthread_mutex_unlock(&lock);
    }
    return (void *)mine;
}

int main(void)
{
    pthread_t threads[THREADS];
    long sum = 0;
    for (int i = 0; i < THREADS; i++)
        if (pthread_create(&threads[i], NULL, work, NULL)) { puts("threads: cannot create a thread"); return 1; }
    for (int i = 0; i < THREADS; i++) {
        void *result;
        if (pthread_join(threads[i], &result)) { puts("threads: cannot join"); return 1; }
        sum += (long)result;
    }
    printf("threads: %d threads, total %ld, thread-local sum %ld\n", THREADS, total, sum);
    if (total != (long)THREADS * ROUNDS || sum != total) return 1;
    puts("threads: ok");
    return 0;
}
