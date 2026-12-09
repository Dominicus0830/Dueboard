// 리뷰 지적: 서버가 tokio 런타임 안에서 blocking HTTP 클라이언트를 만들다가 기동 직후 패닉함.
// 전송 함수는 async 런타임 안에서 만들고 버려도 패닉하지 않아야 한다.
use dueboard::llm::http_transport;
use dueboard::sources::http_fetch;

#[tokio::test]
async fn http_clients_can_be_created_and_dropped_inside_async_runtime() {
    let transport = http_transport();
    let fetch = http_fetch();
    drop(transport);
    drop(fetch);
}
